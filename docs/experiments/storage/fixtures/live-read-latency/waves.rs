            let db_only = std::env::var_os("AZAMI_READ_PROBE_DB_ONLY").is_some();
            let delays: &[_] = if db_only {
                &["delay0"]
            } else {
                &["delay0", "delay2", "delay15", "delay40"]
            };
            let cycles = if db_only { 4 } else { 8 };
            for cycle in 0..cycles {
                for (offset, _) in delays.iter().enumerate() {
                    let phase = delays[(cycle + offset) % delays.len()];
                    for n in 0..4 {
                        let actor = (cycle + n) % actors.len();
                        if !issue(phase, cycle, actor).await { failures += 1; }
                    }
                }
            }
