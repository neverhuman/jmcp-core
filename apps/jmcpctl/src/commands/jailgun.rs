use anyhow::{Context, Result};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command as ProcessCommand,
};

use crate::JailgunCommand;

use super::http::{get_json, post_json, print_json};

pub(super) async fn run_jailgun(
    client: &reqwest::Client,
    server: &str,
    command: JailgunCommand,
) -> Result<()> {
    match command {
        JailgunCommand::Setup {
            url,
            token,
            allowed_urls,
            env_out,
        } => {
            let value = post_json(
                client,
                server,
                "/jailgun/setup",
                &json!({
                    "url": url,
                    "token": token,
                    "allowedUrls": allowed_urls,
                }),
            )
            .await?;
            if let Some(path) = env_out {
                write_jailgun_env_fragment(&path, &url, &token, &allowed_urls)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "status": "written",
                        "envOut": path,
                        "registration": value["registration"],
                    }))?
                );
            } else {
                print_json(&value)?;
            }
        }
        JailgunCommand::Status => {
            let value = get_json(client, server, "/jailgun/status").await?;
            print_json(&value)?;
        }
        JailgunCommand::Doctor => {
            let value = get_json(client, server, "/jailgun/status").await?;
            print_json(&value)?;
            if !value["tokenPresent"].as_bool().unwrap_or(false) {
                anyhow::bail!("Jailgun token is not registered with JMCP");
            }
            if !value["mcpReachable"].as_bool().unwrap_or(false) {
                anyhow::bail!("Jailgun MCP endpoint is not reachable");
            }
        }
    }
    Ok(())
}

fn write_jailgun_env_fragment(
    path: &Path,
    url: &str,
    token: &str,
    allowed_urls: &[String],
) -> Result<()> {
    ensure_safe_env_out_path(path)?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let contents = format!(
        "export JMCP_JAILGUN_URL={}\nexport JMCP_JAILGUN_ALLOWED_URLS={}\nexport JMCP_JAILGUN_TOKEN={}\n",
        shell_quote(url),
        shell_quote(&allowed_urls.join(",")),
        shell_quote(token)
    );
    fs::write(path, contents).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

fn ensure_safe_env_out_path(path: &Path) -> Result<()> {
    let Some(repo_root) = git_repo_root()? else {
        return Ok(());
    };
    let absolute = absolute_path(path)?;
    if !absolute.starts_with(&repo_root) {
        return Ok(());
    }
    let relative = absolute
        .strip_prefix(&repo_root)
        .unwrap_or(&absolute)
        .to_path_buf();
    if git_status(&repo_root, ["ls-files", "--error-unmatch"], &relative)? {
        anyhow::bail!(
            "refusing to write env file to tracked repo path: {}",
            path.display()
        );
    }
    if !git_status(&repo_root, ["check-ignore", "-q"], &relative)? {
        anyhow::bail!(
            "refusing to write env file to non-ignored repo path: {}",
            path.display()
        );
    }
    Ok(())
}

fn git_repo_root() -> Result<Option<PathBuf>> {
    let output = ProcessCommand::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("checking git repository root")?;
    if !output.status.success() {
        return Ok(None);
    }
    let root = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if root.is_empty() {
        Ok(None)
    } else {
        Ok(Some(PathBuf::from(root)))
    }
}

fn git_status<const N: usize>(repo_root: &Path, args: [&str; N], path: &Path) -> Result<bool> {
    let output = ProcessCommand::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .arg(path)
        .output()
        .context("checking git path safety")?;
    Ok(output.status.success())
}

fn absolute_path(path: &Path) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_quote_handles_single_quotes() {
        assert_eq!(shell_quote("abc'def"), "'abc'\"'\"'def'");
    }

    #[test]
    fn writes_env_fragment_outside_repo() {
        let dir = std::env::temp_dir().join(format!("jmcpctl-jailgun-env-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("jailgun.env");

        write_jailgun_env_fragment(
            &path,
            "http://127.0.0.1:8787",
            "secret-token",
            &["http://127.0.0.1:8787".to_owned()],
        )
        .unwrap();

        let contents = fs::read_to_string(&path).unwrap();
        assert!(contents.contains("JMCP_JAILGUN_URL"));
        assert!(contents.contains("JMCP_JAILGUN_TOKEN='secret-token'"));
        let _ = fs::remove_dir_all(dir);
    }
}
