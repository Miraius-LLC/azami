use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn worker_run_routes_only_selected_diagnostics() {
    const LOG: &str = "AZAMI_TEST_HERDR_WARNING_LOG";
    const WARNING: &str = "Herdr observation snapshot timed out; continuity lost";
    if std::env::var_os(LOG).is_some() {
        let mut output = WorkerOutput::default();
        #[cfg(windows)]
        {
            output.service_log =
                Some(std::fs::File::create(std::env::var_os(LOG).unwrap()).unwrap());
        }
        let notices = crate::worker_notices::WorkerNotices::new(true, Language::English);
        output
            .run(&notices, async {
                let caller = thread::current().id();
                tokio::spawn(async move {
                    assert_ne!(thread::current().id(), caller);
                    tracing::warn!(target: "azami_plugin_herdr::observation", "{WARNING}");
                    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
                    crate::owned_mcp::drop_test_pending_result();
                    tracing::warn!(target: "azami_plugin_herdr::observation_other", "other target");
                    tracing::error!(target: "azami_server", "other crate");
                    tracing::info!(target: "azami_plugin_herdr::observation", "below warning");
                })
                .await
                .unwrap();
            })
            .await;
        assert_eq!(output.finish(Ok(()), false, Language::English), 0);
        assert!(output.writer_finished);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("stderr.log");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "worker_output::tests::worker_run_routes_only_selected_diagnostics",
            "--nocapture",
        ])
        .env(LOG, &log)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
    #[cfg(windows)]
    let stderr = std::fs::read_to_string(log).unwrap();
    #[cfg(not(windows))]
    let stderr = String::from_utf8(child.stderr).unwrap();
    let lines: Vec<_> = stderr.lines().collect();
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    {
        assert_eq!(lines.len(), 2, "{stderr:?}");
        assert!(lines[1].contains("report-fixture"), "{stderr:?}");
        assert!(lines[1].contains("report:report-fixture"), "{stderr:?}");
        assert!(lines[1].contains("azami task read"), "{stderr:?}");
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    assert_eq!(lines.len(), 1, "{stderr:?}");
    assert!(lines[0].ends_with(WARNING), "{stderr:?}");
    assert!(lines[0].as_bytes()[0].is_ascii_digit(), "{stderr:?}");
}

fn record(priority: Priority, bytes: Vec<u8>) -> Record {
    Record { priority, bytes }
}

#[test]
fn saturation_retains_first_cause_and_preserves_order() {
    let mut queue = Queue::default();
    queue.push(record(Priority::Cause, b"first cause".to_vec()));
    queue.push(record(Priority::Routine, b"retry".to_vec()));
    for _ in 0..MAX_RECORDS {
        queue.push(record(Priority::Important, b"recovered".to_vec()));
    }
    queue.push(record(Priority::Cause, b"second cause".to_vec()));
    assert_eq!(queue.records.len(), MAX_RECORDS);
    assert_eq!(queue.records.front().unwrap().bytes, b"first cause");
    assert_eq!(queue.records.back().unwrap().bytes, b"second cause");
    assert_eq!(queue.omitted, [1, 2]);

    let mut queue = Queue::default();
    queue.push(record(Priority::Cause, vec![b'a'; MAX_BYTES]));
    queue.push(record(Priority::Cause, vec![b'b'; MAX_BYTES]));
    queue.push(record(Priority::Routine, vec![b'c'; MAX_BYTES + 1]));
    queue.final_record = Some((Stream::Stdout, b"final".to_vec()));
    assert_eq!(queue.bytes, MAX_BYTES);
    assert_eq!(queue.omitted, [1, 1]);
    let shared = Shared {
        queue: Mutex::new(queue),
        ready: Condvar::new(),
    };
    shared.queue.lock().unwrap().closed = true;
    let mut writes = Vec::new();
    drain(&shared, |stream, bytes| {
        writes.push((stream, bytes.to_vec()));
        Ok(())
    });
    let omitted: serde_json::Value = serde_json::from_slice(&writes[0].1).unwrap();
    assert_eq!(omitted["count"], 2);
    assert_eq!(omitted["routine_count"], 1);
    assert_eq!(omitted["priority_count"], 1);
    assert_eq!(writes[1], (Stream::Stderr, vec![b'a'; MAX_BYTES]));
    assert_eq!(writes[2], (Stream::Stdout, b"final".to_vec()));
}

#[test]
fn healthy_output_and_stderr_error_preserve_stdout_result() {
    for fail in [false, true] {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let capture = writes.clone();
        let mut output = WorkerOutput::default();
        let sink = output.start_with(move |stream, bytes| {
            capture.lock().unwrap().push((stream, bytes.to_vec()));
            if fail && stream == Stream::Stderr {
                Err(io::ErrorKind::BrokenPipe.into())
            } else {
                Ok(())
            }
        });
        sink(Priority::Routine, "first".into());
        sink(Priority::Cause, "second".into());
        output.deadline = Some(Instant::now() + EXIT_BUDGET);
        assert_eq!(output.finish(Ok(()), true, Language::English), 0);
        assert!(output.writer_finished);
        let actual = writes.lock().unwrap();
        assert_eq!(actual[0], (Stream::Stderr, b"first\n".to_vec()));
        if !fail {
            assert_eq!(actual[1], (Stream::Stderr, b"second\n".to_vec()));
        }
        assert_eq!(actual.len(), if fail { 2 } else { 3 });
        let last = actual.last().unwrap();
        assert_eq!(last.0, Stream::Stdout);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&last.1).unwrap(),
            serde_json::json!({"result": null})
        );
    }
}

#[test]
fn blocked_file_writer_releases_exit_after_the_same_deadline() {
    let file = tempfile::tempfile().unwrap();
    let (entered, writing) = mpsc::channel();
    let (resume, ready) = mpsc::channel();
    let mut file = file;
    let mut output = WorkerOutput::default();
    let sink = output.start_with(move |_, bytes| {
        entered.send(()).unwrap();
        // Model a file write stalled below the writer. The test owns the
        // release handle and never waits for a real stalled filesystem.
        let _ = ready.recv();
        file.write_all(bytes)
    });
    sink(Priority::Routine, "record".into());
    writing.recv_timeout(Duration::from_secs(2)).unwrap();
    output.deadline = Some(Instant::now()); // Budget already spent by the stopping notice.
    assert_eq!(output.finish(Ok(()), false, Language::English), 0);
    assert!(!output.writer_finished);
    resume.send(()).unwrap();
}

#[test]
fn oversized_terminal_failure_retains_code_and_complete_json() {
    let failure = Failure::CheckFailed {
        next_command: "x".repeat(FINAL_BYTES),
    };
    let expected = failure.report().code;
    let (exit, record) = final_report(Err(failure), true, Language::English);
    let (destination, bytes) = record.unwrap();
    assert_eq!(destination, Stream::Stderr);
    assert!(bytes.len() <= FINAL_BYTES);
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["code"], expected);
    assert_eq!(value["exit_code"], exit);
    assert_eq!(value["message"], "Worker failure details omitted");
}
