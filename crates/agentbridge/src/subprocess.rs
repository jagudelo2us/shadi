// Copyright AGNTCY Contributors (https://github.com/agntcy)
// SPDX-License-Identifier: Apache-2.0

//! Bounded subprocess capture and shutdown for `CliAdapter` implementations.

use std::collections::HashMap;
use std::io;
use std::process::{Child, Command, ExitStatus, Output};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::runtime::{Builder, Handle};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout_at};

const OUTPUT_LIMIT: usize = 1024 * 1024;

type ActivePids = HashMap<u32, Arc<Notify>>;

/// Environment variables holding SHADI's own secrets, or paths to its private
/// keys. agentbridge needs them; the harness it starts does not, and a harness
/// runs prompts from remote peers and replies to them, so it must not inherit
/// them (#484).
pub const WITHHELD_FROM_HARNESS: &[&str] = &[
    // The human root secret every agent key is derived from.
    "SLIM_HUMAN_SEED",
    // One agent's pre-derived signing key (base64).
    "SHADI_AGENT_KEY",
    // Where the keyring holding agent keys lives, and its password file.
    "SHADI_KEYRING_PATH",
    "SHADI_KEYRING_PASSWORD_FILE",
    "SLIM_SHARED_SECRET",
    "SHADI_SSH_PASSPHRASE",
    "SHADI_MEMORY_KEY",
    "SLIM_TLS_KEY",
    "A2A_TLS_KEY",
    "SLIM_AUTH_TOKEN_FILE",
    // The channel manager's API token, as a path.
    "SHADI_CHANNEL_MANAGER_TOKEN_FILE",
    // The GitHub token SHADI publishes to and looks up in the Agent
    // Directory with; agentbridge sets it only on the `dirctl` it runs.
    "DIRECTORY_CLIENT_GITHUB_TOKEN",
    // The 1Password service account token SHADI's 1Password backend uses:
    // it can read the whole vault.
    "OP_SERVICE_ACCOUNT_TOKEN",
    // The key of SHADI's credential vault (#474).
    "SHADI_CREDENTIAL_KEY",
];

/// Remove [`WITHHELD_FROM_HARNESS`] from `cmd`'s environment, whether inherited
/// or set on `cmd`. Call it last, after the adapter's own `env` calls, so no
/// profile setting can put them back.
pub fn withhold_shadi_secrets(cmd: &mut Command) -> &mut Command {
    for name in WITHHELD_FROM_HARNESS {
        cmd.env_remove(name);
    }
    cmd
}

/// For `dirctl`, which needs none of SHADI's or SLIM's settings: removes every
/// `SHADI_*` and `SLIM_*` variable, whether inherited or set on `cmd`, and the
/// rest of [`WITHHELD_FROM_HARNESS`] except the DIR token, which is dirctl's
/// own. Call it before setting dirctl's `DIRECTORY_CLIENT_*` variables.
pub fn withhold_for_dirctl(cmd: &mut Command) -> &mut Command {
    let names: Vec<_> = std::env::vars_os()
        .map(|(name, _)| name)
        .chain(cmd.get_envs().map(|(name, _)| name.to_owned()))
        .filter(|name| {
            let name = name.to_string_lossy();
            name.starts_with("SHADI_") || name.starts_with("SLIM_")
        })
        .collect();
    for name in names {
        cmd.env_remove(name);
    }
    for name in WITHHELD_FROM_HARNESS {
        if *name != "DIRECTORY_CLIENT_GITHUB_TOKEN" {
            cmd.env_remove(name);
        }
    }
    cmd
}

/// Tracks the PIDs of subprocesses for as long as they are running, so they
/// can be killed on demand from anywhere holding a reference to this struct.
///
/// Adapters can run several A2A tasks concurrently, each with its own child.
#[derive(Default)]
pub struct TrackedSubprocess {
    active_pids: Mutex<ActivePids>,
}

impl TrackedSubprocess {
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);

    pub fn new() -> Self {
        Self::default()
    }

    /// Run `cmd` with a five-minute deadline and a one-MiB cap per piped stream.
    /// On timeout or overflow, terminate and reap the child and return an error.
    pub fn output(&self, cmd: &mut Command) -> io::Result<Output> {
        self.output_until(cmd, Instant::now() + Self::DEFAULT_TIMEOUT)
    }

    pub(crate) fn output_until(&self, cmd: &mut Command, deadline: Instant) -> io::Result<Output> {
        let mut run = || {
            let runtime = Builder::new_current_thread().enable_all().build()?;
            let result = runtime.block_on(async {
                if Instant::now() >= deadline {
                    return Err(timed_out());
                }
                let (mut child, stopped) = self.spawn(cmd)?;
                tokio::select! {
                    biased;
                    _ = stopped.notified() => Err(io::Error::new(io::ErrorKind::Interrupted, "adapter subprocess stopped")),
                    result = timeout_at(deadline.into(), child.collect()) => result.map_err(|_| timed_out())?,
                }
            });
            // Tokio uses blocking pipe reads on Windows. A descendant can keep
            // a pipe open after its parent has been terminated.
            #[cfg(windows)]
            runtime.shutdown_background();
            result
        };

        // The synchronous adapter can also be called from a Tokio worker.
        if Handle::try_current().is_ok() {
            std::thread::scope(|scope| {
                std::thread::Builder::new()
                    .spawn_scoped(scope, run)?
                    .join()
                    .map_err(|_| {
                        io::Error::other("adapter subprocess worker stopped unexpectedly")
                    })?
            })
        } else {
            run()
        }
    }

    fn active(&self) -> MutexGuard<'_, ActivePids> {
        self.active_pids
            .lock()
            .unwrap_or_else(|err| err.into_inner())
    }

    fn spawn(&self, cmd: &mut Command) -> io::Result<(TrackedChild<'_>, Arc<Notify>)> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut active = self.active();
        let child = cmd.spawn()?;
        let stopped = Arc::new(Notify::new());
        active.insert(child.id(), Arc::clone(&stopped));
        Ok((
            TrackedChild {
                tracker: self,
                child,
                reaped: false,
            },
            stopped,
        ))
    }

    /// Best-effort: terminate every child currently tracked. A no-op if
    /// nothing is running right now.
    pub fn kill(&self) {
        for (&pid, stop) in self.active().iter() {
            terminate(pid);
            stop.notify_one();
        }
    }
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "adapter subprocess timed out")
}

struct TrackedChild<'a> {
    tracker: &'a TrackedSubprocess,
    child: Child,
    reaped: bool,
}

impl TrackedChild<'_> {
    async fn collect(&mut self) -> io::Result<Output> {
        drop(self.child.stdin.take());
        let stdout = self
            .child
            .stdout
            .take()
            .map(tokio::process::ChildStdout::from_std)
            .transpose()?;
        let stderr = self
            .child
            .stderr
            .take()
            .map(tokio::process::ChildStderr::from_std)
            .transpose()?;
        let (stdout, stderr) =
            tokio::try_join!(read_output(stdout, "stdout"), read_output(stderr, "stderr"),)?;

        // Keep the process unreaped during capture so shutdown can still
        // signal its group if a descendant holds either pipe open.
        let status = loop {
            if let Some(status) = self.try_wait()? {
                break status;
            }
            sleep(Duration::from_millis(20)).await;
        };
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let mut active = self.tracker.active();
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.reaped = true;
            active.remove(&self.child.id());
        }
        Ok(status)
    }
}

impl Drop for TrackedChild<'_> {
    fn drop(&mut self) {
        if !self.reaped {
            let pid = self.child.id();
            self.tracker.active().remove(&pid);
            #[cfg(unix)]
            signal_group(pid, libc::SIGKILL);
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

async fn read_output(pipe: Option<impl AsyncRead + Unpin>, stream: &str) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        (&mut pipe)
            .take(OUTPUT_LIMIT as u64)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() == OUTPUT_LIMIT && pipe.read(&mut [0]).await? != 0 {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                format!("adapter subprocess {stream} exceeded {OUTPUT_LIMIT} bytes"),
            ));
        }
    }
    Ok(bytes)
}

/// SIGTERM, so the child still gets to run its own shutdown path.
#[cfg(unix)]
fn terminate(pid: u32) {
    signal_group(pid, libc::SIGTERM);
}

#[cfg(unix)]
fn signal_group(pid: u32, signal: libc::c_int) {
    // SAFETY: this group was created for the tracked child and its leader
    // has not been reaped while it remains reachable here.
    unsafe { libc::killpg(pid as libc::pid_t, signal) };
}

/// Windows has no signals reachable from another process, so the equivalent
/// is `TerminateProcess` — abrupt, with no shutdown path for the child.
#[cfg(windows)]
fn terminate(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

    // SAFETY: `OpenProcess` returns null rather than a bogus handle when the
    // process has already exited, which is what the check below covers; the
    // handle is used only while open and closed exactly once.
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !handle.is_null() {
            TerminateProcess(handle, 1);
            CloseHandle(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::process::Stdio;

    #[cfg(unix)]
    #[test]
    fn withheld_secrets_dont_reach_the_child() {
        let mut cmd = Command::new("/bin/sh");
        cmd.env("SLIM_HUMAN_SEED", "root-secret")
            .env("A2A_TLS_KEY", "/keys/a2a.key")
            .env("SHADI_AGENT_KEY", "agent-secret")
            .env("HARNESS_OK", "kept")
            .arg("-c")
            .arg("echo ${SLIM_HUMAN_SEED-unset} ${A2A_TLS_KEY-unset} ${SHADI_AGENT_KEY-unset} ${HARNESS_OK-unset}");
        withhold_shadi_secrets(&mut cmd);

        let out = cmd.output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "unset unset unset kept"
        );
    }

    #[cfg(unix)]
    #[test]
    fn dirctl_gets_no_shadi_or_slim_settings_but_keeps_its_token() {
        let mut cmd = Command::new("/bin/sh");
        cmd.env("SHADI_ANYTHING", "x")
            .env("SLIM_ENDPOINT", "node:1")
            .env("A2A_TLS_KEY", "/keys/a2a.key")
            .env("OP_SERVICE_ACCOUNT_TOKEN", "op")
            .env("DIRECTORY_CLIENT_GITHUB_TOKEN", "gh")
            .env("HOME_OK", "kept")
            .arg("-c")
            .arg(
                "echo ${SHADI_ANYTHING-unset} ${SLIM_ENDPOINT-unset} ${A2A_TLS_KEY-unset} \
                 ${OP_SERVICE_ACCOUNT_TOKEN-unset} ${DIRECTORY_CLIENT_GITHUB_TOKEN-unset} \
                 ${HOME_OK-unset}",
            );
        withhold_for_dirctl(&mut cmd);

        let out = cmd.output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "unset unset unset unset gh kept"
        );
    }

    /// Exits successfully straight away.
    #[cfg(unix)]
    fn exits_now() -> Command {
        Command::new("true")
    }

    #[cfg(windows)]
    fn exits_now() -> Command {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "exit", "0"]);
        cmd
    }

    /// Stays alive long enough to be killed out from under the test.
    #[cfg(unix)]
    fn stays_alive() -> Command {
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        cmd
    }

    #[cfg(windows)]
    fn stays_alive() -> Command {
        let mut cmd = Command::new("ping");
        cmd.args(["-n", "31", "127.0.0.1"]);
        cmd
    }

    #[test]
    fn output_runs_command_and_clears_pid_after() {
        let tracked = TrackedSubprocess::new();
        let mut cmd = exits_now();
        let output = tracked.output(&mut cmd).expect("spawn should succeed");
        assert!(output.status.success());
        assert!(tracked.active_pids.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn synchronous_output_can_run_on_a_tokio_worker() {
        let output = TrackedSubprocess::new().output(&mut exits_now()).unwrap();
        assert!(output.status.success());
    }

    #[test]
    fn output_surfaces_spawn_failure_without_stranding_a_pid() {
        let tracked = TrackedSubprocess::new();
        let mut cmd = Command::new("agentbridge-no-such-binary");
        assert!(tracked.output(&mut cmd).is_err());
        assert!(tracked.active_pids.lock().unwrap().is_empty());
    }

    #[test]
    fn kill_on_idle_tracker_is_a_harmless_no_op() {
        let tracked = TrackedSubprocess::new();
        tracked.kill(); // must not panic
    }

    fn run_long_lived(tracked: &TrackedSubprocess) -> io::Result<Output> {
        tracked.output_until(&mut stays_alive(), Instant::now() + Duration::from_secs(10))
    }

    fn wait_until_active(tracked: &TrackedSubprocess, count: usize) {
        let started = Instant::now();
        while tracked.active().len() < count {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn kill_terminates_every_concurrent_child() {
        let tracked = TrackedSubprocess::new();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| run_long_lived(&tracked));
            let second = scope.spawn(|| run_long_lived(&tracked));
            wait_until_active(&tracked, 2);
            tracked.kill();
            for worker in [first, second] {
                assert_eq!(
                    worker.join().unwrap().unwrap_err().kind(),
                    io::ErrorKind::Interrupted
                );
            }
        });
        assert!(tracked.active().is_empty());
    }

    #[test]
    fn a_running_child_is_still_tracked_while_another_finishes() {
        let tracked = TrackedSubprocess::new();
        std::thread::scope(|scope| {
            let long_lived = scope.spawn(|| run_long_lived(&tracked));
            wait_until_active(&tracked, 1);

            tracked
                .output(&mut exits_now())
                .expect("short command runs");
            assert_eq!(tracked.active().len(), 1);
            tracked.kill();
            assert_eq!(
                long_lived.join().unwrap().unwrap_err().kind(),
                io::ErrorKind::Interrupted
            );
        });
        assert!(tracked.active().is_empty());
    }

    #[test]
    fn a_poisoned_tracker_still_runs_and_still_shuts_down() {
        let tracked = Arc::new(TrackedSubprocess::new());
        let poisoner = Arc::clone(&tracked);
        let _ = std::thread::spawn(move || {
            let _held = poisoner.active_pids.lock().unwrap();
            panic!("poison the tracker's lock");
        })
        .join();
        assert!(
            tracked.active_pids.lock().is_err(),
            "lock should be poisoned"
        );

        let mut cmd = exits_now();
        let output = tracked.output(&mut cmd).expect("command still runs");
        assert!(output.status.success());
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| run_long_lived(&tracked));
            wait_until_active(&tracked, 1);
            tracked.kill();
            assert_eq!(
                worker.join().unwrap().unwrap_err().kind(),
                io::ErrorKind::Interrupted
            );
        });
    }

    #[cfg(unix)]
    #[test]
    fn output_deadline_covers_a_descendant_holding_a_pipe_open() {
        let tracked = TrackedSubprocess::new();
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 30 & exit 0"]).stdout(Stdio::piped());
        let started = Instant::now();
        let error = tracked
            .output_until(&mut cmd, started + Duration::from_millis(100))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(tracked.active().is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn deadline_kills_and_reaps_the_linux_child() {
        let tracked = TrackedSubprocess::new();
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                tracked.output_until(&mut stays_alive(), Instant::now() + Duration::from_secs(1))
            });
            wait_until_active(&tracked, 1);
            let pid = *tracked.active().keys().next().unwrap() as libc::pid_t;
            assert_eq!(
                worker.join().unwrap().unwrap_err().kind(),
                io::ErrorKind::TimedOut
            );
            assert!(tracked.active().is_empty());

            let mut status = 0;
            // SAFETY: use the recorded PID and a valid status buffer. WNOHANG
            // ensures the assertion cannot block if the child is still alive.
            assert_eq!(
                unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) },
                -1
            );
            assert_eq!(
                io::Error::last_os_error().raw_os_error(),
                Some(libc::ECHILD)
            );
        });
    }

    #[cfg(unix)]
    #[test]
    fn output_bounds_each_pipe_and_keeps_output_at_the_limit() {
        let tracked = TrackedSubprocess::new();
        let limit = OUTPUT_LIMIT.to_string();
        let mut cmd = Command::new("/bin/sh");
        cmd.args([
            "-c",
            "head -c \"$1\" /dev/zero; head -c \"$1\" /dev/zero >&2",
            "sh",
            &limit,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let output = tracked
            .output_until(&mut cmd, Instant::now() + Duration::from_secs(5))
            .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), OUTPUT_LIMIT);
        assert_eq!(output.stderr.len(), OUTPUT_LIMIT);

        for stream in ["stdout", "stderr"] {
            let mut cmd = Command::new("/bin/sh");
            let redirect = if stream == "stderr" { " >&2" } else { "" };
            cmd.args(["-c", &format!("exec cat /dev/zero{redirect}")])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let error = tracked
                .output_until(&mut cmd, Instant::now() + Duration::from_secs(5))
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
            assert!(error.to_string().contains(stream));
            assert!(tracked.active().is_empty());
        }
    }
}
