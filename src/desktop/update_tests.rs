use super::*;
use std::io::{Cursor, Error as IoError};
use std::path::Path;
use std::time::{Duration, Instant};

fn pkg(bytes: &[u8]) -> Package {
    Package {
        size: bytes.len() as u64,
        hash: format!("{:x}", Sha256::digest(bytes)),
        tag: "v0.0.2".into(),
    }
}

#[test]
fn streamed_progress_counts_written_bytes_and_verifies_only_complete_downloads() {
    struct SmallChunks<R>(R);
    impl<R: Read> Read for SmallChunks<R> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(&mut buf[..1])
        }
    }
    let bytes = [b"MZ".as_slice(), &[b'X'; 998]].concat();
    let p = pkg(&bytes);
    let mut dest = Vec::new();
    let mut events = Vec::new();
    copy_payload(SmallChunks(Cursor::new(&bytes)), &mut dest, &p, |s| {
        events.push(s)
    })
    .unwrap();
    assert_eq!(dest, bytes);
    assert_eq!(events.len(), 101); // no more than one notification per integer percent
    for (i, phase) in events[..100].iter().enumerate() {
        assert_eq!(
            *phase,
            UpdatePhase::Downloading {
                written: (i as u64 + 1) * 10,
                total: 1000
            }
        );
    }
    assert_eq!(events.last(), Some(&UpdatePhase::Verifying));
    let mut partial = Vec::new();
    assert_eq!(
        copy_payload(&bytes[..100], Vec::new(), &p, |s| partial.push(s)),
        Err(Failure::Incomplete)
    );
    assert_eq!(
        partial,
        [UpdatePhase::Downloading {
            written: 100,
            total: 1000
        }]
    );
    let too_large: Vec<u8> = [bytes.as_slice(), &[0]].concat();
    assert_eq!(
        copy_payload(too_large.as_slice(), Vec::new(), &p, |_| {}),
        Err(Failure::Invalid)
    );
    let bad_header = b"XXtest";
    assert_eq!(
        copy_payload(&bad_header[..], Vec::new(), &pkg(bad_header), |_| {}),
        Err(Failure::Invalid)
    );
    let wrong = Package {
        hash: "0".repeat(64),
        ..p
    };
    assert_eq!(
        copy_payload(bytes.as_slice(), Vec::new(), &wrong, |_| {}),
        Err(Failure::Invalid)
    );
}

#[test]
fn write_and_read_errors_never_report_success() {
    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(IoError::other("write"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(IoError::other("read"))
        }
    }
    let p = pkg(b"MZpayload");
    let unexpected = |_| panic!("unexpected progress");
    assert_eq!(
        copy_payload(&b"MZpayload"[..], Broken, &p, unexpected),
        Err(Failure::Install)
    );
    assert_eq!(
        copy_payload(Broken, Vec::new(), &p, unexpected),
        Err(Failure::Network)
    );
}

// A real harmless GUI-subsystem PE fixture: writes a sentinel instead of creating a
// window. No Inno installation, journal, registry, or installed app is ever accessed.
const FIXTURE: &str = r#"
using System;
using System.IO;
using System.Diagnostics;
class Entry {
    static int Main(string[] args) {
        string root = Path.GetDirectoryName(Process.GetCurrentProcess().MainModule.FileName);
        if (!File.Exists(Path.Combine(root, "fixture-only"))) return 90;
        if (args.Length != 0) {
            if (Array.IndexOf(args, "/APPUPDATE=1") < 0 ||
                Array.IndexOf(args, "/DIR=" + root) < 0 ||
                Array.IndexOf(args, "/VERYSILENT") < 0) return 91;
            File.WriteAllText(Path.Combine(root, "setup-started"), "yes");
            if (File.Exists(Path.Combine(root, "deny-install"))) return 5;
            File.Copy(Path.Combine(root, "new-journal.exe"), Path.Combine(root, "test journal.exe"), true);
            return 0;
        }
#if NEW
        string version = "new";
#else
        string version = "old";
#endif
        File.WriteAllText(Path.Combine(root, "opened"), version);
        return 0;
    }
}
"#;

fn compile_fixture(csc: &Path, src: &Path, dest: &Path, new: bool) {
    let output = Command::new(csc)
        .arg("/nologo")
        .arg("/target:winexe")
        .arg(if new { "/define:NEW" } else { "/define:OLD" })
        .arg(format!("/out:{}", dest.display()))
        .arg(src)
        .creation_flags(0x08000000)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "fixture compiler: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn windows_handoff_verifies_installs_and_restarts_the_right_version() {
    let base = env::temp_dir().join(format!(
        "tarkov-update-test-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    // Deliberately never reuse or clean a directory we didn't exclusively create.
    fs::create_dir(&base).unwrap();
    let csc = system()
        .unwrap()
        .parent()
        .unwrap()
        .join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe");
    let src = base.join("fixture.cs");
    fs::write(&src, FIXTURE).unwrap();
    let old = base.join("old.exe");
    let new = base.join("new.exe");
    compile_fixture(&csc, &src, &old, false);
    compile_fixture(&csc, &src, &new, true);
    for (case, expected, code) in [
        ("good", "new", ""),
        ("bad hash", "old", "verify"),
        ("installer error", "old", "install-5"),
    ] {
        // Spaces and an apostrophe in the directory exercise Windows argument quoting.
        let dir = base.join(format!("test's folder {case}"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("fixture-only"), []).unwrap();
        let app = dir.join("test journal.exe");
        let setup = dir.join("Setup-test.exe");
        fs::copy(&old, &setup).unwrap();
        fs::copy(&old, &app).unwrap();
        fs::copy(&new, dir.join("new-journal.exe")).unwrap();
        fs::write(dir.join("journal-sentinel"), b"keep me").unwrap();
        if case == "installer error" {
            fs::write(dir.join("deny-install"), []).unwrap();
        }
        let d = Download {
            path: setup.clone(),
            hash: if case == "bad hash" {
                "0".repeat(64)
            } else {
                pkg(&fs::read(&setup).unwrap()).hash
            },
            handed_off: true,
        };
        let mut previous = Command::new(system().unwrap().join("cmd.exe"))
            .args(["/d", "/c", "exit", "0"])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let pid = previous.id();
        assert!(previous.wait().unwrap().success());
        // Disable the Utility module in this child only. A regression must fail CI
        // without ever opening an interactive error dialog on a developer's desktop.
        let mut helper = handoff_command(&d, &app, pid, HandoffMode::Probe).unwrap();
        let receipt = dir.join("receipt");
        helper.env("TS_TEST_CODE", &receipt);
        let mut helper = helper.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(18);
        let status = loop {
            if let Some(status) = helper.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = helper.kill();
                let _ = helper.wait();
                panic!("helper did not finish: {case}");
            }
            std::thread::sleep(Duration::from_millis(40));
        };
        assert!(status.success(), "{case}: {status}");
        assert_eq!(fs::read_to_string(receipt).unwrap(), code);
        let deadline = Instant::now() + Duration::from_secs(6);
        while fs::read_to_string(dir.join("opened")).unwrap_or_default() != expected
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(fs::read_to_string(dir.join("opened")).unwrap(), expected);
        assert_eq!(dir.join("setup-started").exists(), case != "bad hash");
        assert!(!setup.exists());
        assert_eq!(fs::read(dir.join("journal-sentinel")).unwrap(), b"keep me");
    }
    // Fixtures exit just after writing the marker; Windows may still pin one PE briefly.
    let deadline = Instant::now() + Duration::from_secs(4);
    while let Err(e) = fs::remove_dir_all(&base) {
        assert!(Instant::now() < deadline, "fixture cleanup: {e}");
        std::thread::sleep(Duration::from_millis(50));
    }
}
