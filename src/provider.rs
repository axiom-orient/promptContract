use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::provider_protocol::{
    MAX_ERROR_MESSAGE_CHARS, MAX_PROVIDER_REQUEST_BYTES, MAX_PROVIDER_RESPONSE_BYTES,
    MAX_PROVIDER_STDERR_BYTES, ProviderEnvelope, ProviderRequest,
};

// The bundled adapter accepts a 30-minute turn timeout. Keep one minute of
// command-boundary headroom so an explicitly configured valid turn is not
// terminated by its parent first.
const DEFAULT_PROVIDER_TIMEOUT: Duration = Duration::from_secs(31 * 60);
/// How long a pipe may stay open after the provider process is gone.
const PIPE_DRAIN_GRACE: Duration = Duration::from_secs(5);
const PROVIDER_ENV: &str = "PROMPT_CONTRACT_PROVIDER";

#[cfg(target_os = "macos")]
static PROCESS_SPAWN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn spawn_process(command: &mut Command) -> io::Result<Child> {
    // On macOS, pipe creation and setting CLOEXEC can be separate operations.
    // Serialize launches so one provider cannot inherit another's pipe.
    #[cfg(target_os = "macos")]
    let _spawn_guard = PROCESS_SPAWN_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    command.spawn()
}

pub(crate) trait ContractProvider: Send + Sync {
    fn generate(&self, request: &ProviderRequest) -> Result<ProviderEnvelope, ProviderClientError>;
}

#[derive(Clone, Debug)]
pub(crate) struct CommandProvider {
    executable: PathBuf,
    supervisor: Option<PathBuf>,
    timeout: Duration,
    drain_grace: Duration,
    cancelled: Arc<AtomicBool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProviderClientError {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) retryable: bool,
}

impl ProviderClientError {
    pub(crate) fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        retryable: bool,
    ) -> Self {
        Self {
            code: code.into(),
            message: bounded_message(message.into()),
            retryable,
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        serde_json::json!({
            "status": "error",
            "error": {
                "code": self.code,
                "message": self.message,
                "retryable": self.retryable,
            }
        })
    }

    fn with_cleanup(mut self, cleanup: io::Result<()>) -> Self {
        self.message = bounded_message(append_cleanup_failure(self.message, cleanup));
        self
    }
}

fn append_cleanup_failure(message: String, cleanup: io::Result<()>) -> String {
    match cleanup {
        Ok(()) => message,
        Err(error) => format!("{message}; provider process-tree cleanup failed: {error}"),
    }
}

#[cfg(unix)]
fn terminate_provider_tree(child: &mut Child) -> io::Result<()> {
    let session_id = child.id();
    let wait_error = match child.try_wait() {
        Ok(Some(_)) => None,
        Ok(None) => match child.kill() {
            Ok(()) => child.wait().map(|_| ()).err(),
            Err(kill_error) => match child.try_wait() {
                Ok(Some(_)) => None,
                _ => Some(kill_error),
            },
        },
        Err(error) => Some(error),
    };

    for _ in 0..50 {
        let members = owned_session_members(session_id)?;
        if members.is_empty() {
            return wait_error.map_or(Ok(()), Err);
        }
        for pid in members {
            signal_process(pid);
        }
        thread::sleep(Duration::from_millis(20));
    }

    Err(io::Error::other(format!(
        "owned provider session {session_id} remained after termination"
    )))
}

#[cfg(unix)]
fn owned_session_members(session_id: u32) -> io::Result<Vec<u32>> {
    let output = spawn_process(
        Command::new("/bin/ps")
            .args(["-axo", "pid="])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?
    .wait_with_output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            "/bin/ps could not inspect the owned provider session",
        ));
    }
    let text = String::from_utf8(output.stdout)
        .map_err(|_| io::Error::other("/bin/ps returned non-UTF-8 process data"))?;
    Ok(text
        .lines()
        .filter_map(|line| {
            let pid: u32 = line.trim().parse().ok()?;
            let process = rustix::process::Pid::from_raw(i32::try_from(pid).ok()?)?;
            let session = rustix::process::getsid(Some(process)).ok()?;
            (session.as_raw_pid() == i32::try_from(session_id).ok()?).then_some(pid)
        })
        .collect())
}

#[cfg(unix)]
fn signal_process(pid: u32) {
    if let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
    }
}

#[cfg(all(unix, test))]
fn process_target_exists(target: &str) -> bool {
    spawn_process(
        Command::new("/bin/kill")
            .args(["-0", "--", target])
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
    .and_then(|mut child| child.wait())
    .is_ok_and(|status| status.success())
}

#[cfg(not(unix))]
fn terminate_provider_tree(child: &mut Child) -> io::Result<()> {
    match child.try_wait()? {
        Some(_) => Ok(()),
        None => {
            child.kill()?;
            child.wait().map(|_| ())
        }
    }
}

impl CommandProvider {
    pub(crate) fn resolve(explicit: Option<PathBuf>) -> io::Result<Self> {
        let executable = match explicit {
            Some(path) => path,
            None => match std::env::var_os(PROVIDER_ENV).filter(|value| !value.is_empty()) {
                Some(value) => PathBuf::from(value),
                None => sibling_provider_binary()?,
            },
        };
        validate_provider_reference(&executable)?;
        let supervisor = if cfg!(test) {
            None
        } else {
            let path = sibling_binary("prompt-contract-provider-session")?;
            validate_provider_reference(&path)?;
            Some(path)
        };
        Ok(Self {
            executable,
            supervisor,
            timeout: DEFAULT_PROVIDER_TIMEOUT,
            drain_grace: PIPE_DRAIN_GRACE,
            cancelled: Arc::new(AtomicBool::new(false)),
        })
    }

    #[cfg(test)]
    pub(crate) fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    #[cfg(test)]
    pub(crate) fn with_drain_grace(mut self, drain_grace: Duration) -> Self {
        self.drain_grace = drain_grace;
        self
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

impl ContractProvider for CommandProvider {
    fn generate(&self, request: &ProviderRequest) -> Result<ProviderEnvelope, ProviderClientError> {
        request.validate().map_err(|message| {
            ProviderClientError::new("PROVIDER_REQUEST_INVALID", message, false)
        })?;
        let input = serde_json::to_vec(request).map_err(|_| {
            ProviderClientError::new(
                "PROVIDER_REQUEST_SERIALIZATION_FAILED",
                "provider request could not be serialized",
                false,
            )
        })?;
        if input.len() > MAX_PROVIDER_REQUEST_BYTES {
            return Err(ProviderClientError::new(
                "PROVIDER_REQUEST_TOO_LARGE",
                format!(
                    "provider request is {} bytes; maximum is {MAX_PROVIDER_REQUEST_BYTES}",
                    input.len()
                ),
                false,
            ));
        }

        let mut command = match &self.supervisor {
            Some(supervisor) => {
                let mut command = Command::new(supervisor);
                command.arg(&self.executable);
                command
            }
            None => Command::new(&self.executable),
        };
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn_process(&mut command).map_err(|error| {
            ProviderClientError::new(
                "PROVIDER_START_FAILED",
                format!(
                    "could not start provider {}: {error}",
                    self.executable.display()
                ),
                false,
            )
        })?;

        let (mut stdin, stdout, stderr) =
            match (child.stdin.take(), child.stdout.take(), child.stderr.take()) {
                (Some(stdin), Some(stdout), Some(stderr)) => (stdin, stdout, stderr),
                _ => {
                    let _ = terminate_provider_tree(&mut child);
                    return Err(ProviderClientError::new(
                        "PROVIDER_PIPE_FAILED",
                        "provider process did not expose all configured pipes",
                        false,
                    ));
                }
            };
        // Results travel over channels instead of JoinHandle::join so the
        // deadline also covers a pipe that never reaches end of stream, which
        // happens when a provider descendant inherits the handle and outlives
        // the process this adapter can kill.
        let input_writer = spawn_reporting(move || -> io::Result<()> {
            stdin.write_all(&input)?;
            stdin.write_all(b"\n")?;
            stdin.flush()
        });
        let stdout_reader =
            spawn_reporting(move || read_bounded(stdout, MAX_PROVIDER_RESPONSE_BYTES));
        let stderr_reader =
            spawn_reporting(move || read_bounded(stderr, MAX_PROVIDER_STDERR_BYTES));

        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if self.cancelled.load(Ordering::Acquire) => {
                    let cleanup = terminate_provider_tree(&mut child);
                    return Err(ProviderClientError::new(
                        "PROVIDER_CANCELLED",
                        append_cleanup_failure(
                            "provider cancelled by its owning MCP session".to_owned(),
                            cleanup,
                        ),
                        true,
                    ));
                }
                Ok(None) if started.elapsed() < self.timeout => {
                    thread::sleep(Duration::from_millis(20));
                }
                Ok(None) => {
                    let cleanup = terminate_provider_tree(&mut child);
                    return Err(ProviderClientError::new(
                        "PROVIDER_TIMEOUT",
                        append_cleanup_failure(
                            format!(
                                "provider exceeded the {} ms process deadline",
                                self.timeout.as_millis()
                            ),
                            cleanup,
                        ),
                        true,
                    ));
                }
                Err(error) => {
                    let cleanup = terminate_provider_tree(&mut child);
                    return Err(ProviderClientError::new(
                        "PROVIDER_WAIT_FAILED",
                        append_cleanup_failure(
                            format!("could not observe provider process: {error}"),
                            cleanup,
                        ),
                        true,
                    ));
                }
            }
        };

        if let Err(error) = join_writer(input_writer, self.drain_grace) {
            return Err(error.with_cleanup(terminate_provider_tree(&mut child)));
        }
        let stdout = match join_reader(stdout_reader, "stdout", self.drain_grace) {
            Ok(stdout) => stdout,
            Err(error) => return Err(error.with_cleanup(terminate_provider_tree(&mut child))),
        };
        let stderr = match join_reader(stderr_reader, "stderr", self.drain_grace) {
            Ok(stderr) => stderr,
            Err(error) => return Err(error.with_cleanup(terminate_provider_tree(&mut child))),
        };
        terminate_provider_tree(&mut child).map_err(|error| {
            ProviderClientError::new(
                "PROVIDER_CLEANUP_FAILED",
                format!("provider response completed but owned-session cleanup failed: {error}"),
                true,
            )
        })?;
        if stdout.overflowed {
            return Err(ProviderClientError::new(
                "PROVIDER_RESPONSE_TOO_LARGE",
                format!("provider stdout exceeded the {MAX_PROVIDER_RESPONSE_BYTES}-byte limit"),
                false,
            ));
        }
        if stderr.overflowed {
            return Err(ProviderClientError::new(
                "PROVIDER_STDERR_TOO_LARGE",
                format!("provider stderr exceeded the {MAX_PROVIDER_STDERR_BYTES}-byte limit"),
                false,
            ));
        }

        let envelope: ProviderEnvelope = serde_json::from_slice(&stdout.bytes).map_err(|_| {
            ProviderClientError::new(
                "PROVIDER_PROTOCOL_INVALID",
                format!(
                    "provider returned invalid JSON{}",
                    if stderr.bytes.is_empty() {
                        String::new()
                    } else {
                        " and wrote diagnostics to stderr".to_owned()
                    }
                ),
                false,
            )
        })?;
        envelope
            .validate_for(&request.request_id)
            .map_err(|message| {
                ProviderClientError::new("PROVIDER_PROTOCOL_INVALID", message, false)
            })?;

        match (status.success(), &envelope) {
            (true, ProviderEnvelope::Ok { .. }) => Ok(envelope),
            (false, ProviderEnvelope::Error { error, .. }) => Err(ProviderClientError::new(
                error.code.clone(),
                error.message.clone(),
                error.retryable,
            )),
            (true, ProviderEnvelope::Error { .. }) => Err(ProviderClientError::new(
                "PROVIDER_EXIT_MISMATCH",
                "provider returned an error envelope with a successful exit status",
                false,
            )),
            (false, ProviderEnvelope::Ok { .. }) => Err(ProviderClientError::new(
                "PROVIDER_EXIT_MISMATCH",
                format!(
                    "provider returned a success envelope with exit status {:?}",
                    status.code()
                ),
                false,
            )),
        }
    }
}

fn sibling_provider_binary() -> io::Result<PathBuf> {
    sibling_binary("prompt-contract-vergerail")
}

fn sibling_binary(stem: &str) -> io::Result<PathBuf> {
    let current = std::env::current_exe()?;
    let directory = current.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "current executable has no parent directory",
        )
    })?;
    let mut name = stem.to_owned();
    if cfg!(windows) {
        name.push_str(".exe");
    }
    Ok(directory.join(name))
}

fn validate_provider_reference(path: &Path) -> io::Result<()> {
    if path.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "provider executable must not be empty",
        ));
    }
    if path.components().count() == 1 {
        return Ok(());
    }
    let metadata = std::fs::metadata(path).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "provider executable {} is unavailable: {error}",
                path.display()
            ),
        )
    })?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("provider executable {} is not a file", path.display()),
        ));
    }
    Ok(())
}

struct BoundedRead {
    bytes: Vec<u8>,
    overflowed: bool,
}

fn read_bounded(mut reader: impl Read, maximum: usize) -> io::Result<BoundedRead> {
    let mut bytes = Vec::with_capacity(maximum.min(8192));
    let mut overflowed = false;
    let mut chunk = [0_u8; 8192];
    loop {
        let read = reader.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        let remaining = maximum.saturating_sub(bytes.len());
        let keep = remaining.min(read);
        bytes.extend_from_slice(&chunk[..keep]);
        if keep < read {
            overflowed = true;
        }
    }
    Ok(BoundedRead { bytes, overflowed })
}

/// Runs one pipe worker and reports its result over a channel.
///
/// The worker is deliberately detached: a pipe inherited by a provider
/// descendant can stay open after the direct child is killed, and waiting on
/// the thread itself would put that wait outside every deadline.
fn spawn_reporting<T: Send + 'static>(
    task: impl FnOnce() -> T + Send + 'static,
) -> mpsc::Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(task());
    });
    receiver
}

fn collect_within<T>(
    receiver: &mpsc::Receiver<T>,
    grace: Duration,
    stream: &str,
) -> Result<T, ProviderClientError> {
    receiver
        .recv_timeout(grace)
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => ProviderClientError::new(
                "PROVIDER_PIPE_FAILED",
                format!(
                    "provider {stream} stayed open for {} ms after the process exited; a descendant process may still hold the pipe",
                    grace.as_millis()
                ),
                true,
            ),
            mpsc::RecvTimeoutError::Disconnected => ProviderClientError::new(
                "PROVIDER_PIPE_FAILED",
                format!("provider {stream} worker stopped without reporting a result"),
                false,
            ),
        })
}

fn join_writer(
    result: mpsc::Receiver<io::Result<()>>,
    grace: Duration,
) -> Result<(), ProviderClientError> {
    collect_within(&result, grace, "stdin")?.map_err(|error| {
        ProviderClientError::new(
            "PROVIDER_WRITE_FAILED",
            format!("could not write provider request: {error}"),
            true,
        )
    })
}

fn join_reader(
    result: mpsc::Receiver<io::Result<BoundedRead>>,
    stream: &str,
    grace: Duration,
) -> Result<BoundedRead, ProviderClientError> {
    collect_within(&result, grace, stream)?.map_err(|error| {
        ProviderClientError::new(
            "PROVIDER_PIPE_FAILED",
            format!("could not read provider {stream}: {error}"),
            true,
        )
    })
}

fn bounded_message(mut value: String) -> String {
    if value.chars().count() <= MAX_ERROR_MESSAGE_CHARS {
        return value;
    }
    let boundary = value
        .char_indices()
        .nth(MAX_ERROR_MESSAGE_CHARS - 1)
        .map(|(index, _)| index)
        .expect("oversized string must contain the truncation boundary");
    value.truncate(boundary);
    value.push('…');
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider_protocol::{
        ConversationMessage, ConversationRole, MentalModelPreference, PROVIDER_OPERATION,
        PROVIDER_SCHEMA_VERSION, PermissionPreference, ProviderSettings, ResponseLanguage,
    };

    fn request() -> ProviderRequest {
        ProviderRequest {
            schema_version: PROVIDER_SCHEMA_VERSION,
            operation: PROVIDER_OPERATION.to_owned(),
            request_id: "request-0001".to_owned(),
            conversation: vec![ConversationMessage {
                role: ConversationRole::User,
                content: "개선해줘".to_owned(),
            }],
            settings: ProviderSettings {
                workspace: ".".to_owned(),
                response_language: ResponseLanguage::Ko,
                permission: PermissionPreference::Auto,
                mental_models: MentalModelPreference::Auto,
                prompt_options: Default::default(),
                extra_context: None,
            },
            current_contract: None,
        }
    }

    #[cfg(unix)]
    fn test_session_supervisor(label: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;

        let path = std::env::temp_dir().join(format!(
            "prompt-contract-test-supervisor-{label}-{}-{:?}.pl",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(
            &path,
            "#!/usr/bin/perl\nuse POSIX qw(setsid);\nsetsid() >= 0 or die 'setsid failed';\nexec {$ARGV[0]} @ARGV;\n",
        )
        .expect("write test session supervisor");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("mark test session supervisor executable");
        path
    }

    #[test]
    fn bounded_reader_drains_and_marks_overflow() {
        let value = read_bounded(&b"abcdef"[..], 3).expect("read");
        assert_eq!(value.bytes, b"abc");
        assert!(value.overflowed);
    }

    #[test]
    fn explicit_provider_timeout_can_be_reduced_for_tests() {
        let provider = CommandProvider {
            executable: PathBuf::from("missing-test-provider"),
            supervisor: None,
            timeout: DEFAULT_PROVIDER_TIMEOUT,
            drain_grace: PIPE_DRAIN_GRACE,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
        .with_timeout(Duration::from_millis(1));
        assert_eq!(provider.timeout, Duration::from_millis(1));
    }

    #[test]
    fn default_deadline_covers_the_documented_maximum_adapter_turn() {
        assert!(DEFAULT_PROVIDER_TIMEOUT >= Duration::from_secs(30 * 60));
    }

    /// A provider whose descendant inherits stdout keeps the pipe open after
    /// the direct child exits. The adapter must give up on the drain instead of
    /// blocking a caller that already has a deadline.
    #[cfg(unix)]
    #[test]
    fn inherited_pipe_that_never_closes_ends_in_a_bounded_failure() {
        use std::os::unix::fs::PermissionsExt as _;

        let script = std::env::temp_dir().join(format!(
            "prompt-contract-drain-{}-{:?}.sh",
            std::process::id(),
            std::thread::current().id()
        ));
        let descendant_pid_file = script.with_extension("pid");
        let supervisor = test_session_supervisor("drain");
        std::fs::write(
            &script,
            format!(
                "#!/usr/bin/python3\nimport os, pathlib, sys, time\nsys.stdin.buffer.read()\npid = os.fork()\nif pid == 0:\n    os.setpgid(0, 0)\n    pathlib.Path({descendant_pid_file:?}).write_text(str(os.getpid()))\n    time.sleep(30)\n    os._exit(0)\nprint('{{\"status\":\"ok\"}}', flush=True)\nos._exit(0)\n"
            ),
        )
        .expect("write drain fixture");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("mark drain fixture executable");

        let mut provider = CommandProvider::resolve(Some(script.clone()))
            .expect("resolve drain fixture")
            .with_drain_grace(Duration::from_millis(200));
        provider.supervisor = Some(supervisor.clone());
        let started = Instant::now();
        let error = provider
            .generate(&request())
            .expect_err("an unclosed pipe must fail rather than hang");
        let elapsed = started.elapsed();
        let descendant_pid: u32 = std::fs::read_to_string(&descendant_pid_file)
            .expect("orphaned descendant must publish its pid")
            .parse()
            .expect("descendant pid must be numeric");
        let _ = std::fs::remove_file(&script);
        let _ = std::fs::remove_file(&descendant_pid_file);
        let _ = std::fs::remove_file(&supervisor);

        assert_eq!(error.code, "PROVIDER_PIPE_FAILED");
        assert!(
            error
                .message
                .contains("descendant process may still hold the pipe"),
            "{}",
            error.message
        );
        assert!(
            elapsed < Duration::from_secs(10),
            "drain wait was not bounded: {elapsed:?}"
        );
        assert!(
            !process_target_exists(&descendant_pid.to_string()),
            "reparented provider descendant {descendant_pid} survived pipe cleanup"
        );
    }

    #[cfg(unix)]
    #[test]
    fn timeout_terminates_a_descendant_in_its_own_process_group() {
        use std::os::unix::fs::PermissionsExt as _;

        let stem = format!(
            "prompt-contract-tree-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        );
        let script = std::env::temp_dir().join(format!("{stem}.sh"));
        let descendant_pid_file = std::env::temp_dir().join(format!("{stem}.pid"));
        let supervisor = test_session_supervisor("timeout");
        let source = format!(
            "#!/usr/bin/python3\nimport os, pathlib, sys, time\npid = os.fork()\nif pid == 0:\n    os.setpgid(0, 0)\n    time.sleep(30)\n    os._exit(0)\npathlib.Path({descendant_pid_file:?}).write_text(str(pid))\nsys.stdin.buffer.read()\ntime.sleep(30)\n"
        );
        std::fs::write(&script, source).expect("write process-tree fixture");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("mark process-tree fixture executable");

        let mut provider = CommandProvider::resolve(Some(script.clone()))
            .expect("resolve process-tree fixture")
            .with_timeout(Duration::from_secs(3));
        provider.supervisor = Some(supervisor.clone());
        let error = provider
            .generate(&request())
            .expect_err("hanging provider must reach the process deadline");
        let descendant_pid: u32 = std::fs::read_to_string(&descendant_pid_file)
            .expect("descendant must publish its pid before timeout")
            .parse()
            .expect("descendant pid must be numeric");

        let _ = std::fs::remove_file(&script);
        let _ = std::fs::remove_file(&descendant_pid_file);
        let _ = std::fs::remove_file(&supervisor);
        assert_eq!(error.code, "PROVIDER_TIMEOUT");
        assert!(
            !process_target_exists(&descendant_pid.to_string()),
            "provider descendant {descendant_pid} survived the timeout"
        );
    }

    #[cfg(unix)]
    #[test]
    fn successful_response_terminates_a_detached_owned_session_member() {
        use std::os::unix::fs::PermissionsExt as _;

        let stem = format!(
            "prompt-contract-success-tree-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        );
        let script = std::env::temp_dir().join(format!("{stem}.py"));
        let descendant_pid_file = std::env::temp_dir().join(format!("{stem}.pid"));
        let supervisor = test_session_supervisor("success");
        let source = format!(
            "#!/usr/bin/python3\nimport json, os, pathlib, sys, time\nrequest = json.load(sys.stdin)\npid = os.fork()\nif pid == 0:\n    os.setpgid(0, 0)\n    null = os.open('/dev/null', os.O_RDWR)\n    for descriptor in (0, 1, 2):\n        os.dup2(null, descriptor)\n    pathlib.Path({descendant_pid_file:?}).write_text(str(os.getpid()))\n    time.sleep(30)\n    os._exit(0)\njson.dump({{'status':'ok','schemaVersion':1,'requestId':request['requestId'],'provider':{{'adapter':'test','model':'test-model','attempts':1}},'result':{{'type':'question','question':'완료 기준은?','reason':'success'}}}}, sys.stdout)\nsys.stdout.write('\\n')\nsys.stdout.flush()\n"
        );
        std::fs::write(&script, source).expect("write successful provider fixture");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("mark successful provider fixture executable");

        let mut provider =
            CommandProvider::resolve(Some(script.clone())).expect("resolve successful fixture");
        provider.supervisor = Some(supervisor.clone());
        let response = provider
            .generate(&request())
            .expect("valid provider response must survive owned cleanup");
        let descendant_pid: u32 = std::fs::read_to_string(&descendant_pid_file)
            .expect("detached descendant must publish its pid")
            .parse()
            .expect("descendant pid must be numeric");

        let _ = std::fs::remove_file(&script);
        let _ = std::fs::remove_file(&descendant_pid_file);
        let _ = std::fs::remove_file(&supervisor);
        assert!(matches!(response, ProviderEnvelope::Ok { .. }));
        assert!(
            !process_target_exists(&descendant_pid.to_string()),
            "detached provider descendant {descendant_pid} survived successful response cleanup"
        );
    }

    #[test]
    fn error_message_truncation_preserves_the_character_contract() {
        let message = bounded_message("한".repeat(MAX_ERROR_MESSAGE_CHARS + 1));
        assert_eq!(message.chars().count(), MAX_ERROR_MESSAGE_CHARS);
        assert!(message.ends_with('…'));
    }
}
