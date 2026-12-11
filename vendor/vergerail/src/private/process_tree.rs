use std::io;
use tokio::process::{Child, Command};

/// Immutable process and process-group identity captured immediately after spawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProcessIdentity {
    pub(crate) process_id: Option<u32>,
    pub(crate) process_group_id: Option<u32>,
}

impl ProcessIdentity {
    #[cfg(test)]
    pub(crate) const fn none() -> Self {
        Self {
            process_id: None,
            process_group_id: None,
        }
    }
}

/// Starts the child in an isolated process group when the host supports it.
pub(crate) fn isolate(command: &mut Command) {
    #[cfg(unix)]
    {
        command.process_group(0);
    }
}

/// Captures the direct process and process-group identity before either can exit.
pub(crate) fn capture(child: &Child) -> io::Result<ProcessIdentity> {
    let process_id = child.id();

    #[cfg(unix)]
    {
        use rustix::process::{Pid, getpgid};

        let raw_process_id = process_id.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "child process exited before its process-group identity was captured",
            )
        })?;
        let process = Pid::from_raw(raw_process_id as _).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "child process id cannot identify a Unix process group",
            )
        })?;
        let process_group_id = getpgid(Some(process))
            .map_err(|error| io::Error::from_raw_os_error(error.raw_os_error()))?
            .as_raw_pid();
        let process_group_id = u32::try_from(process_group_id).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Unix process-group id does not fit in the child identity",
            )
        })?;
        Ok(ProcessIdentity {
            process_id: Some(raw_process_id),
            process_group_id: Some(process_group_id),
        })
    }

    #[cfg(not(unix))]
    {
        Ok(ProcessIdentity {
            process_id,
            process_group_id: None,
        })
    }
}

/// Sends an unconditional termination signal to the captured process group.
///
/// The direct child still has to be awaited by the caller so it is reaped. On
/// Unix this remains valid after the direct child has already exited, allowing
/// descendants in the original group to be cleaned up.
pub(crate) fn kill_group(process_group_id: Option<u32>, child: &mut Child) -> io::Result<()> {
    #[cfg(unix)]
    {
        let _ = child;
        kill_group_only(process_group_id)
    }
    #[cfg(not(unix))]
    {
        let _ = process_group_id;
        child.start_kill()
    }
}

/// Sends an unconditional termination signal to the captured process group,
/// even when the direct child has already been reaped.
pub(crate) fn kill_group_only(process_group_id: Option<u32>) -> io::Result<()> {
    #[cfg(unix)]
    {
        use rustix::io::Errno;
        use rustix::process::{Pid, Signal, kill_process_group};

        let Some(raw_group_id) = process_group_id else {
            return Ok(());
        };
        let Some(group) = Pid::from_raw(raw_group_id as _) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "captured process-group id cannot identify a Unix process group",
            ));
        };
        match kill_process_group(group, Signal::KILL) {
            Ok(()) | Err(Errno::SRCH) => Ok(()),
            Err(error) => Err(io::Error::from_raw_os_error(error.raw_os_error())),
        }
    }

    #[cfg(not(unix))]
    {
        let _ = process_group_id;
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{capture, isolate, kill_group, kill_group_only};
    use std::fs;
    use std::process::Stdio;
    use std::time::Duration;
    use tempfile::tempdir;
    use tokio::process::Command;
    use tokio::time::{sleep, timeout};

    #[tokio::test]
    async fn captured_group_cleanup_reaps_descendant_after_leader_exit() {
        let directory = tempdir().expect("temporary process-test root");
        let marker = directory.path().join("descendant.pid");
        let survivor = directory.path().join("survivor");
        let script = format!(
            "(sleep 30; printf survived > '{}') & child=$!; printf '%s' \"$child\" > '{}'; exit 0",
            survivor.display(),
            marker.display(),
        );
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        isolate(&mut command);
        let mut leader = command.spawn().expect("spawn isolated process leader");
        let identity = match capture(&leader) {
            Ok(identity) => identity,
            Err(error) => {
                let process_id = leader.id();
                let _ = kill_group(process_id, &mut leader);
                let _ = timeout(Duration::from_secs(1), leader.wait()).await;
                panic!("capture spawn-time process identity: {error}");
            }
        };

        let result = async {
            timeout(Duration::from_secs(2), async {
                while !marker.exists() {
                    sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .map_err(|_| "descendant marker must appear")?;
            let status = timeout(Duration::from_secs(2), leader.wait())
                .await
                .map_err(|_| "leader wait")?
                .map_err(|_| "leader status")?;
            if !status.success() {
                return Err("leader should exit successfully");
            }
            let descendant_pid = fs::read_to_string(&marker)
                .map_err(|_| "descendant marker")?
                .trim()
                .parse::<u32>()
                .map_err(|_| "descendant pid")?;
            let descendant = rustix::process::Pid::from_raw(descendant_pid as _)
                .ok_or("descendant pid identity")?;
            if rustix::process::test_kill_process(descendant).is_err() {
                return Err("descendant exited before cleanup");
            }

            kill_group(identity.process_group_id, &mut leader)
                .map_err(|_| "captured group cleanup")?;
            sleep(Duration::from_millis(500)).await;
            if survivor.exists() {
                return Err("descendant survived group cleanup");
            }
            Ok(())
        };

        let outcome = result.await;
        let _ = kill_group_only(identity.process_group_id);
        let _ = kill_group(identity.process_group_id, &mut leader);
        let _ = timeout(Duration::from_secs(1), leader.wait()).await;
        if let Err(error) = outcome {
            panic!("{error}");
        }
    }
}
