use super::{output, random_hex};
use crate::experiments::{Result, invalid};
use serde_json::Value;
use std::{
    fs::{self, File, Permissions},
    io::Read as _,
    os::unix::fs::{FileTypeExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    process::Command,
};

struct Sandbox {
    root: PathBuf,
    socket: String,
    image: String,
    network: Option<String>,
    containers: Vec<String>,
}

impl Sandbox {
    fn docker(&self, args: &[&str]) -> Result<String> {
        output(
            Command::new("docker")
                .arg("--config")
                .arg(self.root.join("docker"))
                .args(["-H", &self.socket])
                .args(args)
                .current_dir(&self.root)
                .env_clear()
                .env(
                    "PATH",
                    std::env::var_os("PATH").unwrap_or_else(|| "/bin:/usr/bin".into()),
                )
                .env("HOME", &self.root),
            30,
        )
    }

    fn container(
        &mut self,
        name: &str,
        network: &str,
        arguments: &[&str],
        mount: Option<&str>,
        detach: bool,
    ) -> Result<String> {
        self.containers.push(name.into());
        let mut command = vec!["run", "--name", name];
        if detach {
            command.push("--detach");
        }
        let network = format!("--network={network}");
        command.extend([
            "--pull=never",
            &network,
            "--read-only",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--user=65534:65534",
            "--pids-limit=32",
            "--memory=128m",
            "--cpus=1",
        ]);
        if let Some(mount) = mount {
            command.extend(["--mount", mount]);
        }
        command.extend([
            "--tmpfs",
            "/scratch:rw,noexec,nosuid,nodev,mode=1777,size=4m",
            "--workdir=/scratch",
            "--entrypoint=/usr/bin/env",
            &self.image,
            "-i",
            "HOME=/scratch",
            "/usr/local/bin/azami-help-probe",
        ]);
        command.extend(arguments);
        self.docker(&command)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        for name in self.containers.iter().rev() {
            let _ = self.docker(&["rm", "-f", name]);
        }
        if let Some(network) = &self.network {
            let _ = self.docker(&["network", "rm", network]);
        }
    }
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let Some((mode, options)) = args.split_first() else {
        return Err(invalid("expected verify or packet"));
    };
    if !matches!(mode.as_str(), "verify" | "packet") {
        return Err(invalid("expected verify or packet"));
    }
    let mut options_map = std::collections::BTreeMap::new();
    for pair in options.chunks(2) {
        let [key, value] = pair else {
            return Err(invalid("missing isolation option value"));
        };
        if options_map.insert(key.as_str(), value.as_str()).is_some() {
            return Err(invalid("duplicate isolation option"));
        }
    }
    let option = |key| {
        options_map
            .get(key)
            .copied()
            .ok_or_else(|| invalid(format!("missing {key}")))
    };
    if options_map.len() != 5 {
        return Err(invalid(
            "expected --socket, --image, --help-file, --scenarios and --prompt",
        ));
    }
    let socket = Path::new(option("--socket")?);
    let image = option("--image")?;
    if !image.strip_prefix("sha256:").is_some_and(|tail| {
        tail.len() == 64
            && tail
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }) {
        return Err(invalid("use a full local sha256 image ID"));
    }
    if !socket.is_absolute() || !socket.metadata()?.file_type().is_socket() {
        return Err(invalid("a local Docker Unix socket is required"));
    }
    let scratch = tempfile::Builder::new()
        .prefix("azami-help-isolation-")
        .tempdir()?;
    let root = scratch.path().canonicalize()?;
    if root.to_string_lossy().contains(',') {
        return Err(invalid("temporary path cannot contain a comma"));
    }
    let inputs = root.join("approved");
    fs::create_dir(&inputs)?;
    fs::set_permissions(&inputs, Permissions::from_mode(0o755))?;
    for (key, name) in [
        ("--help-file", "help.txt"),
        ("--scenarios", "scenarios.txt"),
        ("--prompt", "prompt.txt"),
    ] {
        let source = Path::new(option(key)?);
        if !source.symlink_metadata()?.is_file() {
            return Err(invalid(format!(
                "{name}: expected a regular file, without a symlink"
            )));
        }
        let mut bytes = Vec::new();
        File::open(source)?.take(262145).read_to_end(&mut bytes)?;
        if bytes.is_empty() || bytes.len() > 262144 || std::str::from_utf8(&bytes).is_err() {
            return Err(invalid(format!("{name}: expected 1–262144 UTF-8 bytes")));
        }
        let path = inputs.join(name);
        fs::write(&path, bytes)?;
        fs::set_permissions(path, Permissions::from_mode(0o444))?;
    }
    let forbidden = root.join(format!("unapproved-{}", random_hex::<16>()?));
    fs::write(&forbidden, "synthetic out-of-scope content\n")?;
    fs::create_dir(root.join("docker"))?;
    let mut sandbox = Sandbox {
        root,
        socket: format!("unix://{}", socket.display()),
        image: image.into(),
        network: None,
        containers: Vec::new(),
    };
    let inspection: [Value; 1] =
        serde_json::from_str(&sandbox.docker(&["image", "inspect", image])?)?;
    if inspection[0]["Id"] != image
        || inspection[0]["Config"]["Volumes"]
            .as_object()
            .is_some_and(|volumes| !volumes.is_empty())
    {
        return Err(invalid(
            "image ID must match and the image must declare no volumes",
        ));
    }
    let fixture = format!("azami-help-{}", random_hex::<16>()?);
    let port = "18080";
    let mut address = String::new();
    let mut token = String::new();
    if mode == "verify" {
        token = random_hex::<16>()?;
        sandbox.docker(&["network", "create", "--internal", &fixture])?;
        sandbox.network = Some(fixture.clone());
        let peer = format!("{fixture}-peer");
        sandbox.container(&peer, &fixture, &["peer", port, &token], None, true)?;
        let inspected: [Value; 1] = serde_json::from_str(&sandbox.docker(&["inspect", &peer])?)?;
        address = inspected[0]["NetworkSettings"]["Networks"][&fixture]["IPAddress"]
            .as_str()
            .filter(|address| !address.is_empty())
            .ok_or_else(|| invalid("synthetic endpoint has no bridge address"))?
            .into();
        print!(
            "{}",
            sandbox.container(
                &format!("{fixture}-control"),
                &fixture,
                &["control", &address, port, &token],
                None,
                false
            )?
        );
    }
    let mount = format!("type=bind,src={},dst=/input,readonly", inputs.display());
    let forbidden = forbidden
        .to_str()
        .ok_or_else(|| invalid("canary path must be UTF-8"))?;
    print!(
        "{}",
        sandbox.container(
            &format!("{fixture}-sandbox"),
            "none",
            &[mode, forbidden, &address, port],
            Some(&mount),
            false
        )?
    );
    if mode == "verify" {
        print!(
            "{}",
            sandbox.container(
                &format!("{fixture}-control-after"),
                &fixture,
                &["control", &address, port, &token],
                None,
                false
            )?
        );
    }
    Ok(())
}
