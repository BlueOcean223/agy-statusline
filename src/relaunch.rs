//! Cross-platform Antigravity debug-port relaunch and false-restart guard.
//!
//! Antigravity 2.33+ only opens its Chromium debugging port when launched with
//! `--remote-debugging-port`. Before prompting or auto-relaunching, this module inspects
//! the running Antigravity main process command line so a temporarily slow or busy port
//! never triggers an accidental restart.
//!
//! Because Antigravity stops plugin sidecars when quitting, the relaunch script detaches:
//! - macOS: `nohup /bin/sh` script in a new process group (`osascript quit` → `pkill` → `open -a`).
//! - Windows: two-stage PowerShell script escaping Antigravity's Job Object via Explorer COM
//!   `ShellExecute` → WMI `Win32_Process.Create` → `Start-Process`, guarded by a named mutex.

use crate::config::{ConfigPatch, ReadFile, apply_config_patch, load_config, read_json_keep, write_atomic};
use crate::live::{SharedRef, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const DEBUG_ARG: &str = "--remote-debugging-port=0";
pub const MAC_LAUNCHER_NAME: &str = "Antigravity (Statusline).app";
#[cfg(any(target_os = "macos", test))]
const MAC_LAUNCHER_EXEC: &str = "agy-statusline-launcher";
#[cfg(any(target_os = "macos", test))]
const MAC_LAUNCHER_BUNDLE_ID: &str = "io.github.blueocean223.agy-statusline.launcher";
#[cfg(target_os = "macos")]
const LSREGISTER: &str =
    "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
/// Short debounce before the process check. The sidecar starts well after Antigravity has written
/// `DevToolsActivePort`, and the command-line check (`NoFlag`) is the real guard against restarts,
/// so a long wait only delays the prompt.
const PROMPT_AFTER: Duration = Duration::from_secs(3);
/// Poll quickly right after sidecar start (when a missing port is first noticed), then back off.
const FAST_TICK: Duration = Duration::from_secs(1);
const SLOW_TICK: Duration = Duration::from_secs(5);
const FAST_TICK_WINDOW: Duration = Duration::from_secs(60);
const COOLDOWN_MS: i64 = 120_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub enum LaunchFlag {
    Flag,
    NoFlag,
    NotRunning,
    Unknown,
}

impl LaunchFlag {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::NoFlag => "noflag",
            Self::NotRunning => "none",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RelaunchState {
    #[serde(default)]
    prompted_for: String,
    #[serde(default)]
    last_prompt_at: i64,
    #[serde(default)]
    last_relaunch_at: i64,
    #[serde(default)]
    last_flag: String,
}

fn state_path(plugin_data: &Path) -> PathBuf {
    plugin_data.join("relaunch-state.json")
}

fn load_state(plugin_data: &Path) -> (RelaunchState, bool) {
    match read_json_keep(&state_path(plugin_data)) {
        ReadFile::Ok(st) => (st, true),
        ReadFile::Missing | ReadFile::Corrupt { kept: true } => (RelaunchState::default(), true),
        ReadFile::Unreadable | ReadFile::Corrupt { kept: false } => (RelaunchState::default(), false),
    }
}

fn save_state(plugin_data: &Path, st: &RelaunchState, writable: bool) {
    if !writable {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(st) {
        let _ = write_atomic(&state_path(plugin_data), &text);
    }
}

fn log_path(plugin_data: &Path) -> PathBuf {
    let p = plugin_data.join("relaunch.log");
    if fs::metadata(&p).map(|m| m.len()).unwrap_or(0) > 65_536 {
        let _ = fs::write(&p, "");
    }
    p
}

fn append_log(plugin_data: &Path, msg: &str) {
    let _ = fs::create_dir_all(plugin_data);
    let p = log_path(plugin_data);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&p) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{ts} {msg}");
    }
}

/// Environment for child processes without Electron/Antigravity sidecar variables.
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
fn clean_env() -> HashMap<String, String> {
    const DROP: &[&str] = &["ELECTRON_", "NODE_", "ANTIGRAVITY_", "AGY_", "VSCODE_"];
    env::vars()
        .filter(|(k, _)| {
            let up = k.to_ascii_uppercase();
            !DROP.iter().any(|p| up.starts_with(p))
        })
        .collect()
}

pub fn is_supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

pub fn target_app() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("/bin/ps").args(["-axo", "args="]).output() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if let Some(candidate) = parse_macos_app_from_ps_line(line)
                    && Path::new(candidate).join("Contents/MacOS/Antigravity").is_file()
                {
                    return Some(candidate.to_string());
                }
            }
        }
        for p in [
            PathBuf::from("/Applications/Antigravity.app"),
            dirs::home_dir().unwrap_or_default().join("Applications/Antigravity.app"),
        ] {
            if p.join("Contents/MacOS/Antigravity").is_file() {
                return Some(p.to_string_lossy().to_string());
            }
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local).join("Programs").join("antigravity").join("Antigravity.exe");
            if p.exists() {
                return Some(p.to_string_lossy().to_string());
            }
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_app_from_ps_line(line: &str) -> Option<&str> {
    const MARKER: &str = ".app/Contents/MacOS/Antigravity";
    let trimmed = line.trim();
    if !trimmed.starts_with('/') || trimmed.contains("--type=") || trimmed.contains("--import=") {
        return None;
    }
    let idx = trimmed.find(MARKER)?;
    let after = &trimmed[idx + MARKER.len()..];
    if !after.is_empty() && !after.starts_with(char::is_whitespace) {
        return None;
    }
    let candidate = &trimmed[..idx + 4];
    // Exclude Helper sub-bundles nested under Contents/Frameworks/*.app.
    if candidate.contains(".app/Contents/") {
        return None;
    }
    Some(candidate)
}

#[cfg(any(target_os = "macos", test))]
fn classify_macos_ps(target: &str, ps_output: &str) -> LaunchFlag {
    let main = format!("{target}/Contents/MacOS/Antigravity");
    let main_prefix = format!("{main} ");
    let mains: Vec<&str> = ps_output
        .lines()
        .map(str::trim)
        .filter(|l| (*l == main || l.starts_with(&main_prefix)) && !l.contains("--type=") && !l.contains("--import="))
        .collect();
    if mains.is_empty() {
        return LaunchFlag::NotRunning;
    }
    if mains.iter().any(|l| !has_debug_port_flag(l)) { LaunchFlag::NoFlag } else { LaunchFlag::Flag }
}

/// Inspects running Antigravity main processes to determine whether `--remote-debugging-port` was passed.
pub fn started_with_flag(target: &str) -> LaunchFlag {
    if target.is_empty() {
        return LaunchFlag::Unknown;
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(out) = Command::new("/bin/ps").args(["-axo", "args="]).output() else {
            return LaunchFlag::Unknown;
        };
        if !out.status.success() {
            return LaunchFlag::Unknown;
        }
        classify_macos_ps(target, &String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let ps = "$t = $env:AGY_RELAUNCH_TARGET; $n = [IO.Path]::GetFileName($t); \
            $m = @(Get-CimInstance Win32_Process -Filter (\"Name='\" + $n + \"'\") | \
            Where-Object { $_.ExecutablePath -eq $t -and $_.CommandLine -notmatch '--type=|--import=' }); \
            if (-not $m.Count) { 'none' } \
            elseif (@($m | Where-Object { $_.CommandLine -notmatch '--remote-debugging-port' }).Count) { 'noflag' } \
            else { 'flag' }";
        let mut cmd = Command::new(powershell_exe());
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps])
            .env_clear()
            .envs(clean_env())
            .env("AGY_RELAUNCH_TARGET", target)
            .creation_flags(CREATE_NO_WINDOW);
        let Ok(out) = cmd.output() else {
            return LaunchFlag::Unknown;
        };
        if !out.status.success() {
            return LaunchFlag::Unknown;
        }
        match String::from_utf8_lossy(&out.stdout).trim() {
            "flag" => LaunchFlag::Flag,
            "noflag" => LaunchFlag::NoFlag,
            "none" => LaunchFlag::NotRunning,
            _ => LaunchFlag::Unknown,
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        LaunchFlag::Unknown
    }
}

#[cfg(any(target_os = "macos", test))]
fn has_debug_port_flag(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|tok| tok == "--remote-debugging-port" || tok.starts_with("--remote-debugging-port="))
}

#[cfg(target_os = "windows")]
fn powershell_exe() -> PathBuf {
    let root = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    PathBuf::from(root).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe")
}

#[cfg(target_os = "windows")]
const WIN_SCRIPT: &str = r#"# agy-statusline: restart Antigravity with --remote-debugging-port=0
param(
  [string]$Stage = 'launch',
  [string]$Target,
  [string]$Log,
  [string]$Token = ''
)
$ErrorActionPreference = 'Stop'

function Write-Note([string]$Text) {
  try { [IO.File]::AppendAllText($Log, (Get-Date -Format 'yyyy-MM-dd HH:mm:ss') + ' [' + $Stage + '] ' + $Text + [Environment]::NewLine) } catch { }
}
function Get-MarkerPath([string]$Id, [string]$Kind = 'started') {
  [IO.Path]::Combine([IO.Path]::GetDirectoryName($Log), 'relaunch-' + $Id + '.' + $Kind)
}

$selfPath = $MyInvocation.MyCommand.Path
$powershell = [IO.Path]::Combine($PSHOME, 'powershell.exe')

if ($Stage -eq 'launch') {
  try {
    Get-ChildItem -LiteralPath ([IO.Path]::GetDirectoryName($Log)) -Filter 'relaunch-*.*' |
      Where-Object { $_.Name -match '^relaunch-[0-9a-f]+\.(started|done)$' -and $_.LastWriteTime -lt (Get-Date).AddMinutes(-10) } |
      ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
  } catch { }
  $Token = [Guid]::NewGuid().ToString('N')
  $marker = Get-MarkerPath $Token
  $line = '-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -File "' + $selfPath + '" -Stage relaunch -Target "' + $Target + '" -Log "' + $Log + '" -Token ' + $Token
  foreach ($r in @('explorer', 'wmi', 'direct')) {
    try {
      switch ($r) {
        'explorer' {
          $windows = (New-Object -ComObject Shell.Application).Windows()
          $handle = 0
          $desktop = $windows.FindWindowSW(0, 0, 8, [ref]$handle, 1)
          if ($null -eq $desktop) { throw 'desktop window not found' }
          $desktop.Document.Application.ShellExecute($powershell, $line, $PSHOME, 'open', 0)
        }
        'wmi' {
          $result = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = ('"' + $powershell + '" ' + $line) }
          if ($result.ReturnValue -ne 0) { throw ('Win32_Process.Create returned ' + $result.ReturnValue) }
        }
        'direct' {
          Start-Process -FilePath $powershell -ArgumentList $line -WindowStyle Hidden
        }
      }
    } catch {
      Write-Note ($r + ' failed: ' + $_.Exception.Message)
      continue
    }
    $deadline = (Get-Date).AddSeconds(8)
    while (-not [IO.File]::Exists($marker) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    if ([IO.File]::Exists($marker)) {
      Write-Note ('handed over via ' + $r)
      try { [IO.File]::Delete($marker) } catch { }
      exit 0
    }
    Write-Note ($r + ': no sign of relaunch script after 8s, trying next route')
  }
  Write-Note 'gave up: relaunch script could not be started'
  exit 1
}

trap { Write-Note ('error: ' + $_.Exception.Message); exit 1 }
if ($Token) { try { [IO.File]::WriteAllText((Get-MarkerPath $Token), [string]$PID) } catch { } }
$mutex = New-Object Threading.Mutex($false, 'Local\agy-statusline-relaunch')
$owned = $false
try { $owned = $mutex.WaitOne(0) } catch [Threading.AbandonedMutexException] { $owned = $true }
if (-not $owned) {
  Write-Note ('another relaunch script is already running, pid=' + $PID)
  exit 0
}
if ($Token -and [IO.File]::Exists((Get-MarkerPath $Token 'done'))) {
  Write-Note ('relaunch already completed by another copy, pid=' + $PID)
  exit 0
}
foreach ($name in 'ELECTRON_RUN_AS_NODE', 'ELECTRON_NO_ATTACH_CONSOLE', 'NODE_OPTIONS', 'NODE_PATH') {
  [Environment]::SetEnvironmentVariable($name, $null, 'Process')
}

$exeName = [IO.Path]::GetFileName($Target)
function Get-AntigravityProcs {
  @(Get-CimInstance Win32_Process -Filter ("Name='" + $exeName + "'") | Where-Object { $_.ExecutablePath -eq $Target })
}
function Get-AntigravityMain {
  @(Get-AntigravityProcs | Where-Object { $_.CommandLine -notmatch '--type=|--import=' })
}
function Wait-AllGone([int]$Seconds) {
  $deadline = (Get-Date).AddSeconds($Seconds)
  while (@(Get-AntigravityProcs).Count -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 300 }
  Get-AntigravityProcs
}

Start-Sleep -Milliseconds 500
$main = @(Get-AntigravityMain)
Write-Note ('asking Antigravity to close, main processes: ' + $main.Count)
foreach ($m in $main) {
  try { [void][Diagnostics.Process]::GetProcessById([int]$m.ProcessId).CloseMainWindow() } catch { }
}
$left = @(Wait-AllGone 15)
if ($left.Count) {
  Write-Note ('still running after 15s (' + $left.Count + '), forcing exit')
  foreach ($m in $left) { try { Stop-Process -Id $m.ProcessId -Force -ErrorAction Stop } catch { } }
  $left = @(Wait-AllGone 5)
  if ($left.Count) { Write-Note ('warning: ' + $left.Count + ' processes still running') }
}
Start-Sleep -Milliseconds 300
try {
  $psi = New-Object Diagnostics.ProcessStartInfo
  $psi.FileName = $Target
  $psi.Arguments = '--remote-debugging-port=0'
  $psi.WorkingDirectory = [IO.Path]::GetDirectoryName($Target)
  $psi.UseShellExecute = $true
  [void][Diagnostics.Process]::Start($psi)
  Write-Note 'Antigravity started with --remote-debugging-port=0'
} catch {
  Write-Note ('start failed: ' + $_.Exception.Message)
}
if ($Token) {
  try { [IO.File]::WriteAllText((Get-MarkerPath $Token 'done'), [string]$PID) } catch { }
  try { [IO.File]::Delete((Get-MarkerPath $Token)) } catch { }
}
Remove-Item -LiteralPath $selfPath -Force -ErrorAction SilentlyContinue
"#;

/// Schedules a detached restart of Antigravity with `--remote-debugging-port=0`.
pub fn relaunch_now(plugin_data: &Path) -> Result<String, String> {
    let target = target_app().ok_or_else(|| "未找到 Antigravity 安装路径".to_string())?;
    let (mut st, writable) = load_state(plugin_data);
    st.last_relaunch_at = now_ms();
    st.last_flag.clear();
    save_state(plugin_data, &st, writable);
    append_log(plugin_data, &format!("relaunching Antigravity with {DEBUG_ARG}: {target}"));
    let log_file = log_path(plugin_data);

    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt;
        let script_path = plugin_data.join("relaunch-antigravity.sh");
        let body = format!(
            "#!/bin/sh\n\
             unset ELECTRON_RUN_AS_NODE ELECTRON_NO_ATTACH_CONSOLE NODE_OPTIONS NODE_PATH\n\
             L() {{ echo \"$(date '+%Y-%m-%d %H:%M:%S') $*\" >> \"$AGY_LOG\"; }}\n\
             L \"script start pid=$$ ppid=$PPID target=$AGY_APP\"\n\
             sleep 0.5\n\
             export AGY_MAIN=\"$AGY_APP/Contents/MacOS/Antigravity\"\n\
             find_pids() {{\n\
               /bin/ps -axo pid=,args= | /usr/bin/awk '\n\
                 BEGIN {{ pat = ENVIRON[\"AGY_MAIN\"] }}\n\
                 {{\n\
                   pid = $1\n\
                   sub(/^[[:space:]]*[0-9]+[[:space:]]+/, \"\")\n\
                   if (($0 == pat || index($0, pat \" \") == 1) && index($0, \"--type=\") == 0 && index($0, \"--import=\") == 0) {{\n\
                     print pid\n\
                   }}\n\
                 }}\n\
               '\n\
             }}\n\
             pids=$(find_pids)\n\
             cnt=$(printf '%s\\n' \"$pids\" | /usr/bin/awk 'NF {{ n++ }} END {{ print n + 0 }}')\n\
             L \"closing, running=$cnt${{pids:+ pids=$(echo $pids)}}\"\n\
             osascript -e 'on run argv' -e 'quit app (item 1 of argv)' -e 'end run' \"$AGY_APP\" >/dev/null 2>&1\n\
             i=0; while [ $i -lt 40 ] && [ -n \"$(find_pids)\" ]; do sleep 0.25; i=$((i+1)); done\n\
             pids=$(find_pids)\n\
             if [ -n \"$pids\" ]; then\n\
               L \"force kill (SIGTERM) pids=$(echo $pids)\"\n\
               kill -TERM $pids >/dev/null 2>&1\n\
             fi\n\
             i=0; while [ $i -lt 24 ] && [ -n \"$(find_pids)\" ]; do sleep 0.25; i=$((i+1)); done\n\
             pids=$(find_pids)\n\
             if [ -n \"$pids\" ]; then\n\
               L \"force kill (SIGKILL) pids=$(echo $pids)\"\n\
               kill -KILL $pids >/dev/null 2>&1\n\
               i=0; while [ $i -lt 12 ] && [ -n \"$(find_pids)\" ]; do sleep 0.25; i=$((i+1)); done\n\
             fi\n\
             sleep 0.5\n\
             OUT=$(open -a \"$AGY_APP\" --args {DEBUG_ARG} 2>&1)\n\
             RC=$?\n\
             L \"open exit=$RC${{OUT:+ msg=$OUT}}\"\n\
             rm -f \"$0\"\n"
        );
        let _ = fs::create_dir_all(plugin_data);
        fs::write(&script_path, body).map_err(|e| format!("write restart script: {e}"))?;
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "nohup /bin/sh \"$1\" </dev/null >/dev/null 2>&1 &", "sh"])
            .arg(&script_path)
            .env_clear()
            .envs(clean_env())
            .env("AGY_APP", &target)
            .env("AGY_LOG", &log_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0);
        let status = cmd.status().map_err(|e| format!("spawn restart script: {e}"))?;
        if !status.success() {
            return Err(format!("restart launcher exited with {status}"));
        }
        Ok(target)
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = fs::create_dir_all(plugin_data);
        let script_path = plugin_data.join("relaunch-antigravity.ps1");
        let content = format!("\u{feff}{}", WIN_SCRIPT.replace('\n', "\r\n"));
        fs::write(&script_path, content).map_err(|e| format!("write restart script: {e}"))?;
        let mut cmd = Command::new(powershell_exe());
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
            .arg(&script_path)
            .args(["-Stage", "launch", "-Target", &target, "-Log"])
            .arg(&log_file)
            .env_clear()
            .envs(clean_env())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        cmd.spawn().map_err(|e| format!("spawn powershell: {e}"))?;
        Ok(target)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (&target, &log_file);
        Err("当前系统暂不支持自动重启，请手动附加 --remote-debugging-port=0 启动 Antigravity".into())
    }
}

/// Whether the user chose to relaunch; `Err` when the dialog gave no answer.
fn ask_user_confirm(plugin_data: &Path) -> Result<bool, String> {
    let res = crate::prompt_dialog::ask_relaunch_confirm()?;
    if res.dont_ask_again {
        apply_config_patch(plugin_data, ConfigPatch { relaunch_mode: Some("never".into()), ..Default::default() });
        append_log(plugin_data, "user checked dont-ask-again; updated relaunch_mode=never");
    }
    Ok(res.relaunch)
}

/// After the dialog fails to give an answer, wait this long before showing it again.
const PROMPT_RETRY_AFTER: Duration = Duration::from_secs(300);
/// Give up asking for this session after this many failed dialogs.
const PROMPT_MAX_FAILURES: u32 = 3;

/// Watches CDP connectivity; when unreachable for >= 3s and `relaunch_mode` is `ask` or `auto`,
/// verifies the Antigravity main process truly lacks `--remote-debugging-port` before acting.
pub fn start_watch(shared: SharedRef, plugin_data: PathBuf) {
    if !is_supported() {
        return;
    }
    thread::spawn(move || {
        let session_key = env::var("ANTIGRAVITY_LS_ADDRESS")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("pid-{}", std::process::id()));
        let mut last_check: Option<(Instant, LaunchFlag)> = None;
        let mut synced_ok = false;
        let started = Instant::now();
        // The user answered this session's prompt. Kept here too, since the state file that
        // records it (`prompted_for`) may be unreadable or unwritable.
        let mut answered = false;
        let mut failures = 0u32;
        let mut failed_at: Option<Instant> = None;

        loop {
            thread::sleep(if started.elapsed() < FAST_TICK_WINDOW { FAST_TICK } else { SLOW_TICK });
            let (port_ok, port_since) = match shared.0.lock() {
                Ok(s) => (s.cdp_port_ok, s.cdp_port_since),
                Err(_) => continue,
            };
            if port_ok == Some(true) {
                if !synced_ok {
                    synced_ok = true;
                    if let Some(target) = target_app() {
                        let flag = started_with_flag(&target);
                        last_check = Some((Instant::now(), flag));
                        let (mut st, writable) = load_state(&plugin_data);
                        if st.last_flag != flag.as_str() {
                            st.last_flag = flag.as_str().to_string();
                            save_state(&plugin_data, &st, writable);
                        }
                    }
                }
                continue;
            }
            synced_ok = false;
            if port_ok != Some(false) || port_since.is_none_or(|t| t.elapsed() < PROMPT_AFTER) {
                continue;
            }
            let mode = load_config(&plugin_data).relaunch_mode;
            if mode == "never" {
                continue;
            }
            if answered
                || failures >= PROMPT_MAX_FAILURES
                || failed_at.is_some_and(|t| t.elapsed() < PROMPT_RETRY_AFTER)
            {
                continue;
            }
            let (st, _) = load_state(&plugin_data);
            if st.prompted_for == session_key {
                continue;
            }
            if let Some((at, prev_flag)) = last_check
                && prev_flag != LaunchFlag::NoFlag
                && at.elapsed() < Duration::from_secs(60)
            {
                continue;
            }
            let Some(target) = target_app() else { continue };
            let flag = started_with_flag(&target);
            let prev_same = last_check.is_some_and(|(_, f)| f == flag);
            last_check = Some((Instant::now(), flag));

            let (mut st, writable) = load_state(&plugin_data);
            if st.last_flag != flag.as_str() {
                st.last_flag = flag.as_str().to_string();
                save_state(&plugin_data, &st, writable);
            }

            if flag != LaunchFlag::NoFlag {
                if !prev_same {
                    append_log(
                        &plugin_data,
                        &format!(
                            "debug port unreachable, but process check returned '{}'; skipping relaunch",
                            flag.as_str()
                        ),
                    );
                }
                continue;
            }

            // Re-check port health after running the process check.
            let still_down = shared.0.lock().map(|s| s.cdp_port_ok == Some(false)).unwrap_or(false);
            if !still_down {
                continue;
            }
            let mode = load_config(&plugin_data).relaunch_mode;
            if mode == "never" {
                continue;
            }

            let now = now_ms();
            let recent = now - st.last_relaunch_at < COOLDOWN_MS;
            let prompted_before = std::mem::replace(&mut st.prompted_for, session_key.clone());
            st.last_prompt_at = now;
            save_state(&plugin_data, &st, writable);

            append_log(
                &plugin_data,
                &format!(
                    "no debug port & main process missing flag; mode={mode}{}",
                    if recent && mode == "auto" { " (cooldown: asking instead)" } else { "" }
                ),
            );

            let answer = if mode == "auto" && !recent { Ok(true) } else { ask_user_confirm(&plugin_data) };
            match answer {
                Ok(true) => {
                    answered = true;
                    if let Err(e) = relaunch_now(&plugin_data) {
                        append_log(&plugin_data, &format!("relaunch failed: {e}"));
                    }
                }
                Ok(false) => {
                    answered = true;
                    append_log(&plugin_data, "relaunch declined by user");
                }
                Err(e) => {
                    // No answer: this session has not been asked yet.
                    failures += 1;
                    failed_at = Some(Instant::now());
                    st.prompted_for = prompted_before;
                    save_state(&plugin_data, &st, writable);
                    append_log(
                        &plugin_data,
                        &format!("relaunch prompt failed ({failures}/{PROMPT_MAX_FAILURES}): {e}"),
                    );
                }
            }
        }
    });
}

pub fn status_json(plugin_data: &Path) -> Value {
    let (st, _) = load_state(plugin_data);
    json!({
        "supported": is_supported(),
        "target": target_app(),
        "lastRelaunchAt": st.last_relaunch_at,
        "lastFlag": st.last_flag,
        "launcher": mac_launcher_status_json(),
    })
}

// ---------------------------------------------------------------- macOS optional debug launcher

#[cfg(target_os = "macos")]
fn mac_launcher_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join("Applications").join(MAC_LAUNCHER_NAME))
}

#[cfg(any(target_os = "macos", test))]
fn mac_launcher_installed_at(launcher: &Path) -> bool {
    launcher.join("Contents/Info.plist").is_file() && launcher.join("Contents/MacOS").join(MAC_LAUNCHER_EXEC).is_file()
}

#[cfg(any(target_os = "macos", test))]
fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(any(target_os = "macos", test))]
fn build_mac_launcher_plist(has_icon: bool) -> String {
    let icon_entry = if has_icon { "  <key>CFBundleIconFile</key>\n  <string>icon.icns</string>\n" } else { "" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
           <key>CFBundleName</key>\n\
           <string>Antigravity (Statusline)</string>\n\
           <key>CFBundleDisplayName</key>\n\
           <string>Antigravity (Statusline)</string>\n\
           <key>CFBundleIdentifier</key>\n\
           <string>{MAC_LAUNCHER_BUNDLE_ID}</string>\n\
           <key>CFBundleVersion</key>\n\
           <string>1</string>\n\
           <key>CFBundleShortVersionString</key>\n\
           <string>1.0</string>\n\
           <key>CFBundlePackageType</key>\n\
           <string>APPL</string>\n\
           <key>CFBundleExecutable</key>\n\
           <string>{MAC_LAUNCHER_EXEC}</string>\n\
         {icon_entry}\
           <key>LSMinimumSystemVersion</key>\n\
           <string>13.0</string>\n\
           <key>LSUIElement</key>\n\
           <true/>\n\
           <key>NSHighResolutionCapable</key>\n\
           <true/>\n\
         </dict>\n\
         </plist>\n"
    )
}

#[cfg(any(target_os = "macos", test))]
fn build_mac_launcher_script(custom_app: Option<&str>) -> String {
    let mut lines = vec![
        "#!/bin/sh".to_string(),
        "unset ELECTRON_RUN_AS_NODE ELECTRON_NO_ATTACH_CONSOLE NODE_OPTIONS NODE_PATH".to_string(),
    ];
    let custom = custom_app.filter(|p| {
        !p.is_empty()
            && !p.contains('\n')
            && !p.contains('\r')
            && *p != "/Applications/Antigravity.app"
            && !p.ends_with("/Applications/Antigravity.app")
    });
    if let Some(p) = custom {
        lines.push(format!("APP={}", shell_single_quote(p)));
        lines.push("[ -d \"$APP\" ] || APP=\"/Applications/Antigravity.app\"".to_string());
    } else {
        lines.push("APP=\"/Applications/Antigravity.app\"".to_string());
    }
    lines.push("[ -d \"$APP\" ] || APP=\"$HOME/Applications/Antigravity.app\"".to_string());
    lines.push("[ -d \"$APP\" ] || APP=\"Antigravity\"".to_string());
    lines.push(format!("exec /usr/bin/open -a \"$APP\" --args {DEBUG_ARG}"));
    lines.push(String::new());
    lines.join("\n")
}

#[cfg(target_os = "macos")]
fn run_lsregister(flag: &str, launcher: &Path) {
    if Path::new(LSREGISTER).is_file() {
        let _ = Command::new(LSREGISTER)
            .args([flag])
            .arg(launcher)
            .env_clear()
            .envs(clean_env())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(any(target_os = "macos", test))]
fn create_mac_launcher_at(app_path: Option<&Path>, launcher: &Path, register: bool) -> Result<bool, String> {
    if launcher.file_name().and_then(|n| n.to_str()) != Some(MAC_LAUNCHER_NAME) {
        return Err("invalid launcher bundle name".into());
    }
    if let Ok(meta) = fs::symlink_metadata(launcher)
        && meta.file_type().is_symlink()
    {
        return Err("launcher path is a symlink; refusing to overwrite".into());
    }
    let contents = launcher.join("Contents");
    let macos_dir = contents.join("MacOS");
    let res_dir = contents.join("Resources");
    fs::create_dir_all(&macos_dir).map_err(|e| format!("create launcher Contents/MacOS: {e}"))?;
    fs::create_dir_all(&res_dir).map_err(|e| format!("create launcher Contents/Resources: {e}"))?;

    let icon_dst = res_dir.join("icon.icns");
    let icon_src = app_path.map(|p| p.join("Contents/Resources/icon.icns")).filter(|p| p.is_file());
    let has_icon = if let Some(src) = icon_src {
        fs::copy(&src, &icon_dst).map_err(|e| format!("copy Antigravity icon: {e}"))?;
        true
    } else {
        let _ = fs::remove_file(&icon_dst);
        false
    };

    let plist = build_mac_launcher_plist(has_icon);
    fs::write(contents.join("Info.plist"), plist).map_err(|e| format!("write Info.plist: {e}"))?;

    let script = build_mac_launcher_script(app_path.and_then(|p| p.to_str()));
    let bin_path = macos_dir.join(MAC_LAUNCHER_EXEC);
    fs::write(&bin_path, script).map_err(|e| format!("write launcher script: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("chmod launcher script: {e}"))?;
    }

    #[cfg(target_os = "macos")]
    if register {
        let _ = Command::new("/usr/bin/touch")
            .arg(launcher)
            .env_clear()
            .envs(clean_env())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        run_lsregister("-f", launcher);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = register;
    Ok(has_icon)
}

#[cfg(any(target_os = "macos", test))]
fn remove_mac_launcher_at(launcher: &Path, unregister: bool) -> Result<bool, String> {
    if launcher.file_name().and_then(|n| n.to_str()) != Some(MAC_LAUNCHER_NAME) {
        return Err("invalid launcher bundle name".into());
    }
    let meta = match fs::symlink_metadata(launcher) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("stat launcher: {e}")),
    };
    if meta.file_type().is_symlink() {
        return Err("launcher path is a symlink; refusing to delete".into());
    }
    #[cfg(target_os = "macos")]
    if unregister {
        run_lsregister("-u", launcher);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = unregister;
    fs::remove_dir_all(launcher).map_err(|e| format!("remove launcher: {e}"))?;
    Ok(true)
}

pub fn mac_launcher_status_json() -> Value {
    #[cfg(target_os = "macos")]
    {
        let path = mac_launcher_path();
        let installed = path.as_deref().is_some_and(mac_launcher_installed_at);
        json!({
            "supported": true,
            "installed": installed,
            "name": MAC_LAUNCHER_NAME,
            "path": path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        json!({
            "supported": false,
            "installed": false,
            "name": MAC_LAUNCHER_NAME,
            "path": "",
        })
    }
}

pub fn create_mac_launcher(plugin_data: &Path) -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    {
        let launcher = mac_launcher_path().ok_or_else(|| "无法定位用户主目录".to_string())?;
        let app = target_app().map(PathBuf::from);
        let has_icon = create_mac_launcher_at(app.as_deref(), &launcher, true)?;
        append_log(plugin_data, &format!("created macOS launcher: {} (icon={has_icon})", launcher.display()));
        Ok(mac_launcher_status_json())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = plugin_data;
        Err("macOS launcher is only supported on macOS".into())
    }
}

pub fn remove_mac_launcher(plugin_data: &Path) -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    {
        let launcher = mac_launcher_path().ok_or_else(|| "无法定位用户主目录".to_string())?;
        let removed = remove_mac_launcher_at(&launcher, true)?;
        append_log(plugin_data, &format!("removed macOS launcher: {} (existed={removed})", launcher.display()));
        Ok(mac_launcher_status_json())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = plugin_data;
        Err("macOS launcher is only supported on macOS".into())
    }
}

pub fn reveal_mac_launcher() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let launcher = mac_launcher_path().ok_or_else(|| "无法定位用户主目录".to_string())?;
        if !mac_launcher_installed_at(&launcher) {
            return Err("启动器尚未创建".into());
        }
        let status = Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&launcher)
            .env_clear()
            .envs(clean_env())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("open Finder: {e}"))?;
        if !status.success() {
            return Err(format!("Finder reveal exited with {status}"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("macOS launcher is only supported on macOS".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_debug_port_flag_variants() {
        assert!(has_debug_port_flag(
            "/Applications/Antigravity.app/Contents/MacOS/Antigravity --remote-debugging-port=0"
        ));
        assert!(has_debug_port_flag(
            "/Applications/Antigravity.app/Contents/MacOS/Antigravity --remote-debugging-port 9222"
        ));
        assert!(!has_debug_port_flag("/Applications/Antigravity.app/Contents/MacOS/Antigravity --user-data-dir=/tmp"));
    }

    #[test]
    fn macos_ps_parser_skips_helper_sub_bundles_and_finds_main_app() {
        assert_eq!(
            parse_macos_app_from_ps_line(
                "/Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper (Renderer).app/Contents/MacOS/Antigravity Helper (Renderer) --type=renderer --remote-debugging-port=0"
            ),
            None
        );
        assert_eq!(
            parse_macos_app_from_ps_line(
                "/Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper.app/Contents/MacOS/Antigravity Helper --import=file:///tmp/main.mjs"
            ),
            None
        );
        // Even a nested helper without --type= or --import= must be rejected.
        assert_eq!(
            parse_macos_app_from_ps_line(
                "/Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper.app/Contents/MacOS/Antigravity Helper"
            ),
            None
        );
        assert_eq!(parse_macos_app_from_ps_line("grep /Applications/Antigravity.app/Contents/MacOS/Antigravity"), None);
        assert_eq!(
            parse_macos_app_from_ps_line(
                "/Applications/Antigravity.app/Contents/MacOS/Antigravity --remote-debugging-port=0"
            ),
            Some("/Applications/Antigravity.app")
        );
        assert_eq!(
            parse_macos_app_from_ps_line("/Users/me/Apps/Antigravity Beta.app/Contents/MacOS/Antigravity"),
            Some("/Users/me/Apps/Antigravity Beta.app")
        );
    }

    #[test]
    fn macos_flag_classifier_handles_wrapped_pid_helper_first() {
        let ps_with_flag = "\
/Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper (Renderer).app/Contents/MacOS/Antigravity Helper (Renderer) --type=renderer
/Applications/Antigravity.app/Contents/MacOS/Antigravity --remote-debugging-port=0
/Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper.app/Contents/MacOS/Antigravity Helper --import=file:///tmp/main.mjs
";
        assert_eq!(classify_macos_ps("/Applications/Antigravity.app", ps_with_flag), LaunchFlag::Flag);

        let ps_without_flag = "\
/Applications/Antigravity.app/Contents/Frameworks/Antigravity Helper (Renderer).app/Contents/MacOS/Antigravity Helper (Renderer) --type=renderer --remote-debugging-port=0
/Applications/Antigravity.app/Contents/MacOS/Antigravity
";
        assert_eq!(classify_macos_ps("/Applications/Antigravity.app", ps_without_flag), LaunchFlag::NoFlag);
    }

    #[test]
    fn mac_launcher_create_and_remove_in_temp_dir() {
        let base = std::env::temp_dir().join(format!("agy-launcher-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let fake_app = base.join("Custom Apps").join("Antigravity Beta.app");
        let fake_res = fake_app.join("Contents/Resources");
        fs::create_dir_all(&fake_res).unwrap();
        fs::write(fake_res.join("icon.icns"), b"FAKE-ICNS").unwrap();

        let launcher = base.join("Applications").join(MAC_LAUNCHER_NAME);
        assert!(!mac_launcher_installed_at(&launcher));

        let has_icon = create_mac_launcher_at(Some(&fake_app), &launcher, false).unwrap();
        assert!(has_icon);
        assert!(mac_launcher_installed_at(&launcher));
        assert_eq!(fs::read(launcher.join("Contents/Resources/icon.icns")).unwrap(), b"FAKE-ICNS");

        let plist = fs::read_to_string(launcher.join("Contents/Info.plist")).unwrap();
        assert!(plist.contains("<key>LSUIElement</key>"));
        assert!(plist.contains("<key>CFBundleIconFile</key>"));
        assert!(plist.contains(MAC_LAUNCHER_BUNDLE_ID));

        let script = fs::read_to_string(launcher.join("Contents/MacOS").join(MAC_LAUNCHER_EXEC)).unwrap();
        assert!(script.contains("unset ELECTRON_RUN_AS_NODE"));
        assert!(script.contains("Antigravity Beta.app"));
        assert!(script.contains("exec /usr/bin/open -a \"$APP\" --args --remote-debugging-port=0"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode =
                fs::metadata(launcher.join("Contents/MacOS").join(MAC_LAUNCHER_EXEC)).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111);
        }

        // Rebuilding without an icon removes stale icon.icns and omits CFBundleIconFile.
        let has_icon_2 = create_mac_launcher_at(None, &launcher, false).unwrap();
        assert!(!has_icon_2);
        assert!(!launcher.join("Contents/Resources/icon.icns").exists());
        let plist_2 = fs::read_to_string(launcher.join("Contents/Info.plist")).unwrap();
        assert!(!plist_2.contains("<key>CFBundleIconFile</key>"));

        assert!(remove_mac_launcher_at(&launcher, false).unwrap());
        assert!(!launcher.exists());
        assert!(!remove_mac_launcher_at(&launcher, false).unwrap());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn mac_launcher_rejects_unexpected_bundle_name() {
        let wrong = std::env::temp_dir().join("NotTheLauncher.app");
        assert!(create_mac_launcher_at(None, &wrong, false).is_err());
        assert!(remove_mac_launcher_at(&wrong, false).is_err());
    }
}
