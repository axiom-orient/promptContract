use std::io::{self, Read as _};
use std::time::Duration;

use serde_json::Value;

const MAX_RELEASE_BYTES: u64 = 512 * 1024;
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SdkReleaseChannel {
    OpenAiPython,
    OpenAiJavaScript,
}

impl SdkReleaseChannel {
    pub(crate) fn parse(name: &str) -> Result<Self, String> {
        match name {
            "openai-python" => Ok(Self::OpenAiPython),
            "openai-js" => Ok(Self::OpenAiJavaScript),
            _ => Err(format!(
                "unknown SDK {name:?}; expected openai-python or openai-js"
            )),
        }
    }

    pub(crate) fn lookup(self) -> io::Result<String> {
        let (name, endpoint, reference_base) = match self {
            Self::OpenAiPython => (
                "openai-python",
                "https://api.github.com/repos/openai/openai-agents-python/releases/latest",
                "https://github.com/openai/openai-agents-python/releases/tag/",
            ),
            Self::OpenAiJavaScript => (
                "openai-js",
                "https://registry.npmjs.org/@openai%2Fagents/latest",
                "https://www.npmjs.com/package/@openai/agents/v/",
            ),
        };
        let agent = ureq::Agent::config_builder()
            .max_redirects(0)
            .timeout_global(Some(LOOKUP_TIMEOUT))
            .build()
            .new_agent();
        let response = agent
            .get(endpoint)
            .header("Accept", "application/json")
            .header("User-Agent", "promptContract")
            .call()
            .map_err(|error| io::Error::other(format!("SDK release lookup failed: {error}")))?;
        if response.status() != 200 {
            return Err(io::Error::other(format!(
                "SDK release lookup returned HTTP {}",
                response.status()
            )));
        }
        let mut payload = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(MAX_RELEASE_BYTES + 1)
            .read_to_end(&mut payload)?;
        if payload.len() as u64 > MAX_RELEASE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SDK release record exceeds 512 KiB",
            ));
        }
        let release: Value = serde_json::from_slice(&payload)?;
        let version = self.version(&release)?;
        let checked = time::OffsetDateTime::now_utc().date();
        Ok(format!(
            "{name} {version} (checked {checked} UTC) {reference_base}{version}"
        ))
    }

    fn version(self, release: &Value) -> io::Result<&str> {
        let version = match self {
            Self::OpenAiPython if release["draft"] == false && release["prerelease"] == false => {
                release["tag_name"].as_str()
            }
            Self::OpenAiJavaScript if release["name"] == "@openai/agents" => {
                release["version"].as_str()
            }
            _ => None,
        };
        version
            .filter(|value| {
                semver::Version::parse(value.strip_prefix('v').unwrap_or(value)).is_ok()
            })
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "unexpected SDK release record")
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn release_version_belongs_to_the_selected_channel() {
        let python = SdkReleaseChannel::OpenAiPython;
        let js = SdkReleaseChannel::OpenAiJavaScript;
        assert_eq!(
            python
                .version(&json!({"draft":false,"prerelease":false,"tag_name":"v0.27.0"}))
                .unwrap(),
            "v0.27.0"
        );
        assert!(
            python
                .version(&json!({"draft":false,"prerelease":true,"tag_name":"v0.27.1-alpha"}))
                .is_err()
        );
        assert_eq!(
            js.version(&json!({"name":"@openai/agents","version":"0.23.2"}))
                .unwrap(),
            "0.23.2"
        );
        assert!(
            js.version(&json!({"name":"other","version":"0.23.2"}))
                .is_err()
        );
        assert!(
            js.version(&json!({"name":"@openai/agents","version":"0.23.2/other"}))
                .is_err()
        );
    }
}
