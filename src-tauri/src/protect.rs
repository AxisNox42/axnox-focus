//! 본인이 쉽게 못 끄게 하는 프로세스 보호.
//!  1) 프로세스 접근 권한에서 "종료"와 "일시 중지"를 막아 작업 관리자의 [작업 끝내기]가 거부되게 한다.
//!     (관리자 권한으로 올려서 실행한 작업 관리자는 우회할 수 있다. UAC 확인이 한 번 끼는 정도의 장벽이다.)
//!  2) 감시용 보조 프로세스(watchdog)가 본체를 지켜보다가, 정상 종료가 아니게 사라지면 다시 실행한다.
//!     본체도 보조 프로세스를 지켜보며 사라지면 다시 띄운다.
//! 정상 종료(트레이 → 종료 확인)는 quit.flag 파일을 남기고 끝내서 둘 다 조용히 끝난다.
//! macOS: 프로세스 권한으로 종료를 막는 방법이 없어 1)은 없고, 2) 보조 프로세스만 쓴다.
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows::core::w;
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, LocalFree, HLOCAL, WAIT_TIMEOUT};
#[cfg(windows)]
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
#[cfg(windows)]
use windows::Win32::Security::{SetKernelObjectSecurity, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
#[cfg(windows)]
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const QUIT_FLAG: &str = "quit.flag";
static QUITTING: AtomicBool = AtomicBool::new(false);

#[cfg(not(windows))]
pub fn protect_self() -> bool {
    false
}

#[cfg(not(windows))]
fn is_alive(pid: u32) -> bool {
    // 신호 0: 보내지 않고 있는지만 확인
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

#[cfg(not(windows))]
fn wait_exit(pid: u32) {
    while is_alive(pid) {
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(not(windows))]
fn spawn_hidden(args: &[String]) -> Option<u32> {
    let exe = std::env::current_exe().ok()?;
    std::process::Command::new(exe).args(args).spawn().ok().map(|c| c.id())
}

/// 모두에게 종료(0x1)·일시 중지(0x800)를 거부하고, 시스템/관리자/소유자에게만 전체 권한을 준다.
#[cfg(windows)]
pub fn protect_self() -> bool {
    // SAFETY: 널로 끝나는 SDDL 문자열을 변환하고, 현재 프로세스에 적용한 뒤 변환된 메모리를 해제한다.
    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:(D;;0x0801;;;WD)(A;;0x1FFFFF;;;SY)(A;;0x1FFFFF;;;BA)(A;;0x1FFFFF;;;OW)"),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .is_err()
        {
            return false;
        }
        let ok = SetKernelObjectSecurity(GetCurrentProcess(), DACL_SECURITY_INFORMATION, sd).is_ok();
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        ok
    }
}

/// pid 프로세스가 끝날 때까지 기다린다. 이미 없으면 바로 돌아온다.
#[cfg(windows)]
fn wait_exit(pid: u32) {
    // SAFETY: 열린 핸들은 대기 후 닫는다.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, INFINITE);
            let _ = CloseHandle(h);
        }
    }
}

#[cfg(windows)]
fn is_alive(pid: u32) -> bool {
    // SAFETY: 열린 핸들은 확인 후 닫는다.
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) => {
                let alive = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
                let _ = CloseHandle(h);
                alive
            }
            Err(_) => false,
        }
    }
}

#[cfg(windows)]
fn spawn_hidden(args: &[String]) -> Option<u32> {
    let exe = std::env::current_exe().ok()?;
    std::process::Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).spawn().ok().map(|c| c.id())
}

/// 보조 프로세스 본체. 본체가 정상 종료가 아니게 사라지면 다시 실행한다.
pub fn run_watchdog(mut main_pid: u32, dir: PathBuf) {
    protect_self();
    loop {
        wait_exit(main_pid);
        let flag = dir.join(QUIT_FLAG);
        if flag.exists() {
            let _ = std::fs::remove_file(flag);
            return;
        }
        // 비정상 종료: 잠깐 쉬었다가 다시 실행 (계속 죽는 경우 폭주 방지)
        std::thread::sleep(Duration::from_secs(1));
        let started = Instant::now();
        loop {
            if let Some(pid) = spawn_hidden(&["--hidden".into(), "--wd".into(), std::process::id().to_string()]) {
                main_pid = pid;
                break;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
        if started.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_secs(3));
        }
    }
}

/// 본체 쪽: 보호를 켜고, 보조 프로세스가 없으면 띄우고, 사라지면 다시 띄운다.
pub fn start(dir: &Path, existing_watchdog: Option<u32>) {
    protect_self();
    let _ = std::fs::remove_file(dir.join(QUIT_FLAG));
    let dir = dir.to_path_buf();
    std::thread::Builder::new()
        .name("protect".into())
        .spawn(move || {
            let me = std::process::id();
            let mut wd = existing_watchdog;
            loop {
                if QUITTING.load(Ordering::SeqCst) {
                    return;
                }
                if !wd.is_some_and(is_alive) {
                    wd = spawn_hidden(&["--watchdog".into(), me.to_string(), dir.to_string_lossy().into_owned()]);
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        })
        .ok();
}

/// 정상 종료 직전에 호출: 보조 프로세스가 다시 실행하지 않도록 표시한다.
pub fn mark_quitting(dir: &Path) {
    QUITTING.store(true, Ordering::SeqCst);
    let _ = std::fs::write(dir.join(QUIT_FLAG), b"1");
}

#[cfg(test)]
mod tests {
    /// 보호를 건 뒤 자기 자신을 taskkill 로 끄려 하면 거부돼야 한다.
    /// cargo test --lib protect -- --ignored --nocapture
    #[test]
    #[ignore]
    fn taskkill_is_denied_after_protect() {
        assert!(super::protect_self());
        let out = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &std::process::id().to_string()])
            .output()
            .unwrap();
        println!("{} {}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(!out.status.success(), "taskkill 이 성공했다면 이 줄에 도달하지 못한다");
    }
}
