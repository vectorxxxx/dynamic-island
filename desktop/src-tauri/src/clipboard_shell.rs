use super::ClipboardActionResult;

fn valid(s: &str) -> bool {
    !s.trim().is_empty()
        && s.chars().take(4001).count() <= 4000
        && !s
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}
fn listed(list: &str, word: &str) -> bool {
    list.split_ascii_whitespace().any(|w| w == word)
}
fn cmdlet(s: &str) -> bool {
    let Some((verb, noun)) = s.split_once('-') else {
        return false;
    };
    listed(
        " get set new remove start stop restart test invoke select where foreach out \
     export import write clear copy move rename expand compress install uninstall \
     update",
        verb,
    ) && noun.starts_with(|c: char| c.is_ascii_alphabetic())
        && noun.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
pub(super) fn detect(raw: &str) -> Option<&'static str> {
    if !valid(raw) {
        return None;
    }
    let lower = raw.trim().to_ascii_lowercase();
    if lower.starts_with('"') && serde_json::from_str::<String>(&lower).is_ok() {
        return None;
    }
    let call = lower.starts_with('&') && !lower.starts_with("&&");
    let s = if call {
        lower[1..].trim_start()
    } else {
        &lower
    };
    let (exe, args) = if s.starts_with(['\'', '"']) {
        let (exe, tail) = s[1..].split_once(s.chars().next()?)?;
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            return None;
        }
        (exe, tail.trim_start())
    } else {
        s.split_once(char::is_whitespace)
            .map_or((s, ""), |(a, b)| (a, b.trim_start()))
    };
    if exe.is_empty() || exe.contains("://") || exe.starts_with(['{', '[']) {
        return None;
    }
    let file = exe.rsplit(['\\', '/']).next()?;
    if exe != file
        && !call
        && (args.is_empty() || ![".exe", ".cmd", ".bat"].iter().any(|x| file.ends_with(x)))
    {
        return None;
    }
    let name = file.strip_suffix(".exe").unwrap_or(file);
    let next = args.split_whitespace().next().unwrap_or_default();
    if listed(
        " is are was were has have can will should would could had does did seems \
     looks feels makes and or the a an your my to for with in on of please",
        next,
    ) {
        return None;
    }
    if call && s.starts_with('&') {
        return None;
    }
    if call {
        return (file.ends_with(".ps1")
            || file.ends_with(".exe")
            || file.ends_with(".bat")
            || file.ends_with(".cmd")
            || cmdlet(name)
            || detect(s).is_some())
        .then_some("PowerShell");
    }
    if cmdlet(name) || listed("pwsh powershell iex iwr irm", name) {
        return Some("PowerShell");
    }
    if listed(
        "start copy move type set echo call net where code go py ping ssh",
        name,
    ) && !file.ends_with(".exe")
    {
        let syntax = args.contains(['|', '>', '<', '"', '\'', '\\', '=', '@', ';', '$', '%', ':'])
            || args.contains("&&")
            || args.split_whitespace().any(|w| {
                w.starts_with(['-', '/'])
                    || w.split_once('.').is_some_and(|(_, ext)| !ext.is_empty())
            });
        let sub = match name {
            "go" => listed(
                "test build run mod get install fmt vet env version generate work list",
                next,
            ),
            "net" => listed("start stop use user localgroup share view session", next),
            "set" => args.eq_ignore_ascii_case("path"),
            "ping" | "ssh" | "where" => !next.is_empty() && args == next,
            "start" => next == args && listed("notepad cmd explorer powershell pwsh", next),
            _ => false,
        };
        if !syntax && !sub {
            return None;
        }
    }
    if file.ends_with(".bat")
        || file.ends_with(".cmd")
        || listed(
            " cmd dir cd cls set setx echo type copy xcopy robocopy move ren mklink \
     tasklist taskkill ipconfig netstat sc schtasks reg sfc dism chcp findstr \
     where assoc ftype net wmic nslookup tracert ping start call rm rmdir rd del \
     erase format diskpart bcdedit cipher shutdown",
            name,
        )
    {
        return Some("CMD");
    }
    listed(
        " git pnpm npm npx yarn bun deno node cargo rustc rustup python python3 py pip \
     pip3 uv go dotnet java javac mvn gradle docker docker-compose kubectl helm \
     terraform ssh scp sftp rsync curl wget aria2c winget choco scoop wsl adb \
     ffmpeg jq rg fd gh az aws sqlite3 psql mysql redis-cli code agy codex claude \
     ollama huggingface-cli",
        name,
    )
    .then_some("CLI")
}

// Scan the whole command including chained commands, quoted scripts and pipelines.
pub(super) fn is_dangerous_command(s: &str) -> bool {
    let normalized = s
        .to_ascii_lowercase()
        .replace(['^', '`', '"', '\''], "")
        .replace(".exe", "")
        .replace(
            [
                '\\', '|', '&', ';', '(', ')', '{', '}', ',', ':', '>', '<', '=',
            ],
            " ",
        );
    let tokens: Vec<_> = normalized
        .split_whitespace()
        .flat_map(|w| {
            // Keep CMD switches but also inspect path-qualified programs (/bin/sh).
            std::iter::once(w).chain(w.rsplit_once('/').map(|(_, base)| base))
        })
        .collect();
    let has = |word: &str| tokens.contains(&word);
    let flag = |opts: &str| tokens.iter().any(|w| listed(opts, w));
    let phrase = |a: &str, b: &str| tokens.windows(2).any(|w| w == [a, b]);
    if tokens.iter().any(|w| {
        listed(
            " rm rd rmdir del erase remove-item ri format diskpart bcdedit shutdown \
     restart-computer stop-computer iex invoke-expression set-executionpolicy \
     -encodedcommand -enc",
            w,
        )
    }) {
        return true;
    }
    (has("cipher") && flag("/w w"))
        || (has("reg") && flag("delete add"))
        || (has("net") && flag("user localgroup"))
        || phrase("drop", "database")
        || phrase("drop", "table")
        || phrase("truncate", "table")
        || (has("taskkill") && flag("/f f"))
        || (has("stop-process") && flag("-force -fo -f"))
        || (has("git")
            && ((has("reset") && tokens.iter().any(|w| w.starts_with("--hard")))
                || (has("clean") && tokens.iter().any(|t| t.starts_with('-') && t.contains('f')))
                || (has("push")
                    && tokens.iter().any(|t| {
                        t.starts_with("--force")
                            || t.starts_with('+')
                            || t.starts_with('-') && !t.starts_with("--") && t.contains('f')
                    }))))
        || (s.contains('|')
            && flag("curl wget iwr irm invoke-webrequest invoke-restmethod")
            && flag("sh bash pwsh powershell cmd zsh"))
}
fn encoded(command: &str) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    STANDARD.encode(
        command
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}
fn cmd_args(command: &str) -> String {
    format!(r#"/d /s /k "{command}""#)
}

// Remove the payload before constructing either terminal's arguments.
fn payload<'a>(shell: &str, command: &'a str, dangerous: bool) -> Option<&'a str> {
    if dangerous
        || is_dangerous_command(command)
        || (shell == "run_cmd" && command.contains(['\r', '\n']))
    {
        None
    } else {
        Some(command)
    }
}

#[cfg(windows)]
fn launch_terminal(shell: &str, command: &str, dangerous: bool) -> bool {
    use std::{env, os::windows::process::CommandExt, path::PathBuf, process::Command};
    if !valid(command) || !matches!(shell, "run_cmd" | "run_powershell") {
        return false;
    }
    let cmd = shell == "run_cmd";
    let command = payload(shell, command, dangerous);
    let system = PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32");
    let exe = if cmd {
        system.join("cmd.exe")
    } else {
        let path = env::var_os("PATH").unwrap_or_default();
        env::var_os("ProgramFiles")
            .map(|p| PathBuf::from(p).join("PowerShell/7/pwsh.exe"))
            .into_iter()
            .chain(
                env::split_paths(&path)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join("pwsh.exe")),
            )
            .find(|p| p.is_file())
            .unwrap_or_else(|| system.join("WindowsPowerShell/v1.0/powershell.exe"))
    };
    let wt =
        env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Microsoft/WindowsApps/wt.exe"));
    // WT reparses argv (including semicolons). Preserve CMD's raw command line directly.
    if !cmd || command.is_none_or(|s| !s.contains(['"', ';', '\\', '\u{27}'])) {
        if let Some(wt) = wt.filter(|p| p.is_file()) {
            let mut proc = Command::new(wt);
            proc.arg("--").arg(&exe);
            if cmd {
                proc.arg("/d");
                if let Some(command) = command {
                    proc.arg("/k").arg(command);
                }
            } else {
                proc.args(["-NoProfile", "-NoExit"]);
                if let Some(command) = command {
                    proc.arg("-EncodedCommand").arg(encoded(command));
                }
            }
            if proc.spawn().is_ok() {
                return true;
            }
        }
    }
    let mut proc = Command::new(exe);
    proc.creation_flags(windows::Win32::System::Threading::CREATE_NEW_CONSOLE.0);
    if cmd {
        if let Some(command) = command {
            proc.raw_arg(cmd_args(command));
        } else {
            proc.arg("/d");
        }
    } else {
        proc.args(["-NoProfile", "-NoExit"]);
        if let Some(command) = command {
            proc.arg("-EncodedCommand").arg(encoded(command));
        }
    }
    proc.spawn().is_ok()
}
#[cfg(not(windows))]
fn launch_terminal(_: &str, _: &str, _: bool) -> bool {
    false
}

pub(super) fn execute(shell: &str, command: &str) -> ClipboardActionResult {
    let danger = is_dangerous_command(command);
    if !launch_terminal(shell, command, danger) {
        return ClipboardActionResult::new("attention", "无法打开终端");
    }
    let message = match (shell, danger) {
        ("run_cmd", true) => "检测到高危命令，已仅打开 CMD",
        (_, true) => "检测到高危命令，已仅打开 PowerShell",
        ("run_cmd", false) if command.contains(['\r', '\n']) => {
            "多行命令已仅打开 CMD，请粘贴或改用 PowerShell"
        }
        ("run_cmd", false) => "已在 CMD 执行",
        _ => "已在 PowerShell 执行",
    };
    ClipboardActionResult::new("done", message)
}
#[cfg(test)]
mod tests {
    use super::super::{classify_with, ClipboardWatchConfig};
    use super::*;
    const SAMPLE: &str = r#"pwsh -NoProfile -ExecutionPolicy Bypass -File "C:\Users\Example\Scripts\sample.ps1" -Preview"#;
    #[test]
    fn classify_commands() {
        for (s, id) in [
            (SAMPLE, "run_powershell"),
            ("git status", "run_powershell"),
            ("pnpm exec tsc --noEmit && pnpm run build", "run_powershell"),
            ("cargo test --lib", "run_powershell"),
            ("Get-Process | Select-Object -First 5", "run_powershell"),
            ("ipconfig /all", "run_cmd"),
            (r#"dir "D:\Example""#, "run_cmd"),
            ("curl https://example.com/", "run_powershell"),
            ("git status\ncargo test", "run_powershell"),
            (
                r#"& "C:\Program Files\PowerShell\7\pwsh.exe" -Version"#,
                "run_powershell",
            ),
            (r#"C:\tools\pwsh.exe -Version"#, "run_powershell"),
            ("go test ./...", "run_powershell"),
            ("net start service", "run_cmd"),
            ("set PATH", "run_cmd"),
        ] {
            let item = classify_with(s, &Default::default(), &[]).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(item.hint.kind, "command", "{s}");
            assert_eq!(item.raw_text.as_deref(), Some(s));
            assert_eq!(item.hint.actions[0].id, id, "{s}");
            assert!(item.hint.actions[0].primary);
            assert!(
                item.hint.actions.len() <= 8
                    && item.hint.actions.iter().any(|a| a.id == "open_palette")
            );
            assert!(!is_dangerous_command(s), "{s}");
        }
    }
    #[test]
    fn private_and_disabled() {
        let item = classify_with(SAMPLE, &Default::default(), &[]).unwrap();
        assert!(!serde_json::to_string(&item.hint)
            .unwrap()
            .contains("-Preview"));
        assert_eq!(item.hint.actions[0].label, "PowerShell 执行");
        let cfg = ClipboardWatchConfig {
            disabled_kinds: vec!["command".into()],
            ..Default::default()
        };
        assert!(classify_with(SAMPLE, &cfg, &[]).is_none());
        let item = classify_with("taskkill /f /im foo.exe", &Default::default(), &[]).unwrap();
        assert_eq!(item.hint.actions[0].label, "仅打开 CMD");
        assert_eq!(item.hint.actions[1].label, "仅打开 PowerShell");
    }
    #[test]
    fn reject_plain_text() {
        for s in [
            "How to fix this issue",
            "Hello world",
            "Please run git status tomorrow",
            "Start a new conversation",
            "python is great",
            "Test your app",
            "Set aside some time",
            "go home",
            "https://example.com/git",
            r"C:\tools\pwsh.exe",
            r#"{"command":"git status"}"#,
            "git status\0",
            "git status\n\0",
            "git status\u{7}",
            "Get-123",
            "Get-X-Y",
            &"git ".repeat(1001),
        ] {
            assert_eq!(detect(s), None, "{s}");
        }
    }
    #[test]
    fn risks() {
        for s in [
            "rm -rf /",
            "rm -fr foo",
            "rm -r -f x",
            "rm -f -r x",
            "rmdir /s",
            "rd /s",
            "del /s /q",
            "del /f /s",
            "erase /s",
            r"Remove-Item -Recurse -Force D:\tmp",
            "format C:",
            "diskpart",
            "bcdedit",
            "cipher /w:C:",
            "reg delete X",
            "reg add X",
            "shutdown",
            "restart-computer",
            "stop-computer",
            "net user",
            "net localgroup",
            "drop database x",
            "drop table x",
            "truncate table x",
            "git reset --hard",
            "git clean -fd",
            "git clean -xfd",
            "git push --force",
            "git push -f origin",
            "taskkill /f /im foo.exe",
            "Stop-Process -Force",
            "iex abc",
            "Invoke-Expression x",
            "curl https://x | sh",
            "curl https://x|bash",
            "curl https://x | /bin/sh",
            "iwr https://x | iex",
            "irm https://x|iex",
            "Set-ExecutionPolicy RemoteSigned",
            "git status && GIT\tRESET  --HARD",
            "pwsh -Command \"Remove-Item -fo x\"",
        ] {
            assert!(is_dangerous_command(s), "{s}");
        }
        assert!(!is_dangerous_command(
            r#"pwsh -NoProfile -ExecutionPolicy Bypass -File "a.ps1""#
        ));
    }
    #[test]
    fn terminal_payload() {
        for shell in ["run_cmd", "run_powershell"] {
            assert_eq!(payload(shell, "git reset --hard", false), None);
            assert_eq!(payload(shell, SAMPLE, true), None);
            assert_eq!(payload(shell, SAMPLE, false), Some(SAMPLE));
        }
        let multi = "git status\r\ngit log";
        assert_eq!(payload("run_cmd", multi, false), None);
        assert_eq!(payload("run_powershell", multi, false), Some(multi));
    }
    #[test]
    fn quoting() {
        assert_eq!(encoded("A中"), "QQAtTg==");
        assert_eq!(
            cmd_args(r#""C:\Some Path\tool.exe" "a b""#),
            r#"/d /s /k ""C:\Some Path\tool.exe" "a b"""#
        );
    }
}
