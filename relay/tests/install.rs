//! web/relay/install.sh, run for real against a release made here (this build's program, signed with a key made
//! for the test), into a folder of its own (DESTDIR) with stand-ins for systemctl, useradd, chown and ufw on the PATH,
//! to check what it writes and what it refuses. No real systemd, nothing outside the test's folder, no network.

#[cfg(unix)]
use std::path::{Path, PathBuf};

#[cfg(unix)]
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(unix)]
fn sha256(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// A minisign key from a seed: its public key's text, and a way to sign a file as minisign (and
/// tools/make-update-key.py) does.
#[cfg(unix)]
struct Key {
    pair: ring::signature::Ed25519KeyPair,
    id: [u8; 8],
}

#[cfg(unix)]
impl Key {
    fn new(seed: u8) -> Key {
        Key { pair: ring::signature::Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap(), id: [seed; 8] }
    }

    fn public(&self) -> String {
        use ring::signature::KeyPair;
        base64(&[b"Ed".as_slice(), &self.id, self.pair.public_key().as_ref()].concat())
    }

    fn sign(&self, data: &[u8]) -> String {
        let signature = self.pair.sign(data);
        let trusted = "timestamp:1796824923\tfile:SHA256SUMS.txt";
        let global = self.pair.sign(&[signature.as_ref(), trusted.as_bytes()].concat());
        format!("untrusted comment: signature from a test key\n{}\ntrusted comment: {trusted}\n{}\n", base64(&[b"Ed".as_slice(), &self.id, signature.as_ref()].concat()), base64(global.as_ref()))
    }
}

#[cfg(unix)]
#[allow(clippy::disallowed_methods)]
fn command(program: &str) -> std::process::Command {
    // A test's own programs (sh, tar), run where no window can open.
    std::process::Command::new(program)
}

/// A release folder as GitHub's would be: the tarball, SHA256SUMS.txt and its signature.
#[cfg(unix)]
fn make_release(folder: &Path, key: &Key) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let arch = std::env::consts::ARCH;
    let name = format!("limoniter-relay-{version}-{arch}-linux");
    let inside = folder.join(&name);
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_limoniter-relay"), inside.join("limoniter-relay")).unwrap();
    let tarball = format!("{name}.tar.gz");
    assert!(command("tar").arg("-czf").arg(&tarball).arg(&name).current_dir(folder).status().unwrap().success());
    std::fs::remove_dir_all(&inside).unwrap();
    let sums = format!("{}  {tarball}\n{}  Limoniter-{version}-x86_64.AppImage\n", sha256(&std::fs::read(folder.join(&tarball)).unwrap()), "0".repeat(64));
    std::fs::write(folder.join("SHA256SUMS.txt"), &sums).unwrap();
    std::fs::write(folder.join("SHA256SUMS.txt.minisig"), key.sign(sums.as_bytes())).unwrap();
    tarball
}

/// Stand-ins for the system's programs, each noting how it was called.
#[cfg(unix)]
fn make_fakes(bin: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(bin).unwrap();
    let fakes = [
        ("systemctl", "echo \"systemctl $*\" >>\"$CALLS\""),
        ("useradd", "echo \"useradd $*\" >>\"$CALLS\"; touch \"$CALLS.user\""),
        ("id", "[ -f \"$CALLS.user\" ]"),
        ("chown", "echo \"chown $*\" >>\"$CALLS\""),
        ("ufw", "if [ \"$1\" = status ]; then echo 'Status: active'; else echo \"ufw $*\" >>\"$CALLS\"; fi"),
    ];
    for (name, body) in fakes {
        let path = bin.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[cfg(unix)]
struct Bench {
    dir: PathBuf,
    root: PathBuf,
    calls: PathBuf,
    script: PathBuf,
}

#[cfg(unix)]
impl Bench {
    fn new(name: &str, key: &Key) -> Bench {
        let dir = std::env::temp_dir().join(format!("limoniter-relay-install-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        std::fs::create_dir_all(root.join("run/systemd/system")).unwrap();
        make_fakes(&dir.join("bin"));
        // The installer as published, with the test's key in place of Limoniter's.
        let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../web/relay/install.sh")).unwrap();
        let real_key = format!("PUBLIC_KEY='{}'", limoniter_relay::update::PUBLIC_KEY);
        assert!(script.contains(&real_key));
        let script_path = dir.join("install.sh");
        std::fs::write(&script_path, script.replace(&real_key, &format!("PUBLIC_KEY='{}'", key.public()))).unwrap();
        Bench { calls: dir.join("calls.log"), dir, root, script: script_path }
    }

    /// Runs the installer with a shell, giving whether it worked and what it printed.
    fn install(&self, shell: &[&str], args: &[&str]) -> (bool, String) {
        let path = format!("{}:{}", self.dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
        let output = command(shell[0]).args(&shell[1..]).arg(&self.script).args(args).env("DESTDIR", &self.root).env("PATH", path).env("CALLS", &self.calls).env_remove("SUDO_USER").stdin(std::process::Stdio::null()).output().unwrap();
        (output.status.success(), format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(&self.calls).unwrap_or_default()
    }

    fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.root.join(path)).unwrap_or_default()
    }
}

#[cfg(unix)]
fn have(program: &str) -> bool {
    command("sh").arg("-c").arg(format!("command -v {program}")).output().is_ok_and(|o| o.status.success())
}

/// The shells to run it with: the system's sh, and dash (Debian's and Ubuntu's sh) where it's here. Busybox's
/// (Alpine's) runs its own chown and the rest before the stand-ins on the PATH, so it's only given the script to
/// read through, in the next test.
#[cfg(unix)]
fn shells() -> Vec<Vec<&'static str>> {
    let mut shells = vec![vec!["sh"]];
    if have("dash") {
        shells.push(vec!["dash"]);
    }
    shells
}

/// Whether the installer stopped because nothing here can check an Ed25519 signature: macOS's openssl is LibreSSL,
/// which can't, so there (without minisign) it says so before downloading anything, and the rest of a test is left
/// to Linux, where the installer is meant to run. Anywhere else that's a failure.
#[cfg(unix)]
fn cant_check_signatures_here(ok: bool, said: &str) -> bool {
    let cant = said.contains("can't check the release's Ed25519 signature: OpenSSL 1.1.1 or later can.");
    assert!(!cant || (!ok && cfg!(target_os = "macos")), "{said}");
    if cant {
        eprintln!("This openssl can't check Ed25519 signatures, and the installer said so: {said}");
    }
    cant
}

#[cfg(unix)]
#[test]
fn the_installer_is_plain_posix_sh() {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/relay/install.sh");
    for shell in [&["sh", "-n"][..], &["dash", "-n"], &["busybox", "sh", "-n"]] {
        if have(shell[0]) {
            let output = command(shell[0]).args(&shell[1..]).arg(script).output().unwrap();
            assert!(output.status.success(), "{shell:?}: {}", String::from_utf8_lossy(&output.stderr));
        }
    }
    if have("shellcheck") {
        let output = command("shellcheck").args(["-s", "sh", script]).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    }
}

#[cfg(unix)]
#[test]
fn the_installer_installs_checks_and_upgrades_in_place() {
    use std::os::unix::fs::PermissionsExt;
    let key = Key::new(7);
    let bench = Bench::new("good", &key);
    let release = bench.dir.join("release");
    std::fs::create_dir_all(&release).unwrap();
    make_release(&release, &key);
    let shells = shells();
    let first_shell: Vec<&str> = shells.last().unwrap().clone();
    let (ok, said) = bench.install(&first_shell, &["--from", release.to_str().unwrap(), "--yes", "--address", "203.0.113.7", "--name", "Jolyon"]);
    if cant_check_signatures_here(ok, &said) {
        return;
    }
    assert!(ok, "{said}");
    assert!(said.contains("Its signature and SHA-256 are Limoniter's."), "{said}");
    assert!(said.contains(&format!("Limoniter team relay {} is running on 203.0.113.7:7457.", env!("CARGO_PKG_VERSION"))), "{said}");
    assert!(said.contains('█'), "the first pass's QR code");

    // The program, and the command on the PATH.
    let program = bench.root.join("opt/limoniter-relay/limoniter-relay");
    assert_eq!(std::fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(std::fs::read_link(bench.root.join("usr/local/bin/limoniter-relay")).unwrap(), PathBuf::from("/opt/limoniter-relay/limoniter-relay"));
    // Its settings, explained.
    let config = bench.read("etc/limoniter-relay/config.toml");
    assert!(config.contains("address = \"203.0.113.7\"") && config.contains("port = 7457") && config.contains("quic_port = 7842") && config.contains("# The TCP port"), "{config}");
    // A hardened unit, with no right to low ports on 7457.
    let unit = bench.read("etc/systemd/system/limoniter-relay.service");
    for line in ["User=limoniter-relay", "ExecStart=/opt/limoniter-relay/limoniter-relay serve --config /etc/limoniter-relay/config.toml", "NoNewPrivileges=yes", "ProtectSystem=strict", "ReadWritePaths=/var/lib/limoniter-relay", "CapabilityBoundingSet=\n", "WantedBy=multi-user.target"] {
        assert!(unit.contains(line), "{line} in\n{unit}");
    }
    assert!(!unit.contains("AmbientCapabilities"), "{unit}");
    // Its folder, the relay's alone, with the first pass in it (as a hash) and the certificate.
    let data = bench.root.join("var/lib/limoniter-relay");
    assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
    let passes = limoniter_relay::Passes::load(&data).unwrap();
    assert_eq!(passes.active().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Jolyon"]);
    // The pass printed is that one, with the certificate's fingerprint.
    let line = said.lines().find(|l| l.trim_start().starts_with("Jolyon ")).unwrap();
    let link = limoniter_relay::PassLink::parse(line.trim_start().trim_start_matches("Jolyon").trim()).unwrap();
    assert_eq!((link.host.as_str(), link.port), ("203.0.113.7", 7457));
    assert_eq!(link.fp, limoniter_relay::certs::kept_fingerprint(&data));
    assert!(passes.check(&link.pass).is_some());
    // The system's side: its user made, its folder given to it, the service started, the firewall asked about.
    let calls = bench.calls();
    for call in ["useradd --system", "chown limoniter-relay:limoniter-relay", "systemctl daemon-reload", "systemctl enable --quiet limoniter-relay", "systemctl restart limoniter-relay", "ufw allow 7457/tcp", "ufw allow 7842/udp"] {
        assert!(calls.contains(call), "{call} in\n{calls}");
    }

    // Again, on port 443: an upgrade in place, which keeps the passes and only gains the right to the low port.
    std::fs::remove_file(&bench.calls).unwrap();
    for shell in &shells {
        let (ok, said) = bench.install(shell, &["--from", release.to_str().unwrap(), "--yes", "--port", "443"]);
        assert!(ok, "{shell:?}: {said}");
        assert!(said.contains("its passes and mailbox are as they were") && said.contains("Passes made already: Jolyon"), "{said}");
        assert!(!said.contains('█'), "no new pass");
    }
    let again = limoniter_relay::Passes::load(&data).unwrap();
    assert_eq!(again.list, passes.list, "the same passes");
    assert!(bench.read("etc/limoniter-relay/config.toml").contains("port = 443"));
    assert!(bench.read("etc/limoniter-relay/config.toml").contains("address = \"203.0.113.7\""), "kept");
    assert!(bench.read("etc/systemd/system/limoniter-relay.service").contains("AmbientCapabilities=CAP_NET_BIND_SERVICE"));
    assert!(!bench.calls().contains("useradd"), "its user is there already");
    let _ = std::fs::remove_dir_all(&bench.dir);
}

#[cfg(unix)]
#[test]
fn the_installer_refuses_a_download_that_isnt_limoniters() {
    let key = Key::new(7);
    let bench = Bench::new("bad", &key);
    let from = |name: &str| bench.dir.join(name).to_str().unwrap().to_string();
    let install = |folder: &str| bench.install(&["sh"], &["--from", folder, "--yes", "--address", "203.0.113.7"]);

    // A changed download.
    std::fs::create_dir_all(from("changed")).unwrap();
    let tarball = make_release(Path::new(&from("changed")), &key);
    let mut bytes = std::fs::read(bench.dir.join("changed").join(&tarball)).unwrap();
    bytes.push(0);
    std::fs::write(bench.dir.join("changed").join(&tarball), bytes).unwrap();
    let (ok, said) = install(&from("changed"));
    if cant_check_signatures_here(ok, &said) {
        return;
    }
    assert!(!ok && said.contains("isn't what the release's signed list says"), "{said}");

    // A list changed after it was signed.
    std::fs::create_dir_all(from("list")).unwrap();
    make_release(Path::new(&from("list")), &key);
    let sums = std::fs::read_to_string(bench.dir.join("list/SHA256SUMS.txt")).unwrap();
    std::fs::write(bench.dir.join("list/SHA256SUMS.txt"), sums.replace(&"0".repeat(64), &"1".repeat(64))).unwrap();
    let (ok, said) = install(&from("list"));
    assert!(!ok && said.contains("signature doesn't match"), "{said}");

    // Signed by someone else's key.
    std::fs::create_dir_all(from("other")).unwrap();
    make_release(Path::new(&from("other")), &Key::new(9));
    let (ok, said) = install(&from("other"));
    assert!(!ok && said.contains("different key"), "{said}");

    // A trusted comment swapped.
    std::fs::create_dir_all(from("comment")).unwrap();
    make_release(Path::new(&from("comment")), &key);
    let signature = std::fs::read_to_string(bench.dir.join("comment/SHA256SUMS.txt.minisig")).unwrap();
    std::fs::write(bench.dir.join("comment/SHA256SUMS.txt.minisig"), signature.replace("file:SHA256SUMS.txt", "file:other.txt")).unwrap();
    let (ok, said) = install(&from("comment"));
    assert!(!ok && said.contains("trusted comment"), "{said}");

    // Nothing was installed by any of them.
    assert!(!bench.root.join("opt/limoniter-relay").exists() && !bench.root.join("etc/limoniter-relay").exists());
    assert!(bench.calls().is_empty());
    let _ = std::fs::remove_dir_all(&bench.dir);
}
