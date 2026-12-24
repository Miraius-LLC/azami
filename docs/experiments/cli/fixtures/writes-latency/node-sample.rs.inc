                if std::env::var_os("AZAMI_WRITES_INDIVIDUAL").is_some() {
                    let until = tokio::time::Instant::now() + Duration::from_secs(90);
                    loop {
                        let process = std::process::Command::new("/bin/ps")
                            .args(["-axo", "comm="]).output().unwrap();
                        assert!(process.status.success());
                        let busy = String::from_utf8_lossy(&process.stdout).lines().any(|name| {
                            matches!(name.trim().trim_matches(|ch| ch == ('(') || ch == (')'))
                                .rsplit('/').next().unwrap_or(""),
                                "cargo" | "cargo-nextest" | "rustc" | "nextest" | "sccache")
                        });
                        if !busy { break; }
                        assert!(tokio::time::Instant::now() < until, "no quiet service sample window");
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
                let build_start = std::time::SystemTime::now();
                let (status, elapsed, body, stderr) = output(args).await;
                let build_end = std::time::SystemTime::now();
                let epoch_ms = |time: std::time::SystemTime| {
                    time.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
                };
                println!("window\t{label}\t{round}\t{}\t{}", epoch_ms(build_start), epoch_ms(build_end));
