use std::{fs, future::pending, io::Write, path::Path, thread};

use super::*;

const MODE: &str = "ONEPACE_WATCHDOG_TEST_MODE";
const DIR: &str = "ONEPACE_WATCHDOG_TEST_DIR";

fn command(mode: &str, dir: &Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "process::tests::watchdog_fixture", "--nocapture"])
        .env(MODE, mode)
        .env(DIR, dir);
    command
}

#[test]
fn watchdog_fixture() {
    let Ok(mode) = std::env::var(MODE) else {
        return;
    };
    let directory = std::path::PathBuf::from(std::env::var_os(DIR).unwrap());
    if mode == "child" {
        fs::write(directory.join("ready"), b"ready").unwrap();
        thread::sleep(Duration::from_millis(1_400));
        fs::write(directory.join("escaped"), b"descendant survived").unwrap();
        return;
    }
    let mut stderr = std::io::stderr().lock();
    stderr.write_all(b"old beginning\n").unwrap();
    stderr.write_all(&[b'x'; TAIL_BYTES * 2]).unwrap();
    stderr.write_all(b"\nlast diagnostic\n").unwrap();
    stderr.flush().unwrap();
    if mode == "error" {
        std::process::exit(7);
    }
    if mode == "ok" {
        return;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "process::tests::watchdog_fixture", "--nocapture"])
        .env(MODE, "child")
        .spawn()
        .unwrap();
    child.wait().unwrap();
}

#[tokio::test]
async fn preserves_bounded_stderr_on_success_and_failure() {
    let directory = tempfile::tempdir().unwrap();
    let watchdog = Duration::from_secs(5);
    let success = run_process_with_watchdog(command("ok", directory.path()), watchdog, pending())
        .await
        .unwrap();
    assert!(success.status.success());
    assert_eq!(success.stderr_tail.len(), TAIL_BYTES);
    assert!(success.stderr_tail.ends_with("last diagnostic\n"));
    assert!(!success.stderr_tail.contains("old beginning"));
    let error = run_process_with_watchdog(command("error", directory.path()), watchdog, pending())
        .await
        .unwrap_err();
    assert!(matches!(error, ProcessError::Exit { status, stderr_tail }
        if status.code() == Some(7) && stderr_tail.ends_with("last diagnostic\n")));
}

#[tokio::test]
async fn timeout_and_cancel_stop_grandchildren() {
    let timeout_dir = tempfile::tempdir().unwrap();
    let cancel_dir = tempfile::tempdir().unwrap();
    let drop_dir = tempfile::tempdir().unwrap();
    let dropped = tokio::spawn(run_process_with_watchdog(
        command("tree", drop_dir.path()),
        Duration::from_secs(5),
        pending(),
    ));
    let (timed_out, cancelled) = tokio::join!(
        run_process_with_watchdog(
            command("tree", timeout_dir.path()),
            Duration::from_millis(750),
            pending()
        ),
        run_process_with_watchdog(
            command("tree", cancel_dir.path()),
            Duration::from_secs(5),
            async {
                while !cancel_dir.path().join("ready").exists() {
                    time::sleep(Duration::from_millis(10)).await;
                }
            }
        )
    );
    assert!(timeout_dir.path().join("ready").exists());
    assert!(
        matches!(timed_out.unwrap_err(), ProcessError::Timeout { stderr_tail, .. } if stderr_tail.ends_with("last diagnostic\n"))
    );
    assert!(
        matches!(cancelled.unwrap_err(), ProcessError::Cancelled { stderr_tail } if stderr_tail.ends_with("last diagnostic\n"))
    );
    assert!(drop_dir.path().join("ready").exists());
    dropped.abort();
    assert!(dropped.await.unwrap_err().is_cancelled());
    time::sleep(Duration::from_millis(1_450)).await;
    assert!(!timeout_dir.path().join("escaped").exists());
    assert!(!cancel_dir.path().join("escaped").exists());
    assert!(!drop_dir.path().join("escaped").exists());
}
