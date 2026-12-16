use std::env;
use std::error::Error;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

const REQUIRED_CARGO_TOML: &str = r#"[package]
name = "zs_verified_crate"
version = "0.1.0"
edition = "2021"

[lints.rust]
unsafe_code = "forbid"
"#;

struct Config {
    task: String,
    repo_dir: String,
    max_iters: usize,
    step_timeout_secs: u64,
    provider: String,
    plan_model: String,
    code_model: String,
    audit_model: String,
    ledger_path: String,
    verify_ledger: bool,
    redteam_tests: bool,
}

fn parse_args() -> Config {
    let args: Vec<String> = env::args().collect();
    let mut task = String::from(
        "Implement a thread-safe bounded ring buffer in src/lib.rs with push, pop, len, capacity, and thorough unit tests.",
    );
    let mut repo_dir = String::from("./zs_workspace");
    let mut max_iters: usize = 3;
    let mut step_timeout_secs: u64 = 240;
    let mut verify_ledger = false;
    let mut redteam_tests = true;

    let provider = env::var("ZS_PROVIDER").unwrap_or_else(|_| "llamacpp".to_string());
    let def = env::var("ZS_MODEL").unwrap_or_else(|_| "local-model".to_string());
    let plan_model = env::var("ZS_PLAN_MODEL").unwrap_or_else(|_| def.clone());
    let code_model = env::var("ZS_CODE_MODEL").unwrap_or_else(|_| def.clone());
    let audit_model = env::var("ZS_AUDIT_MODEL").unwrap_or(def);
    let home = env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let ledger_path =
        env::var("ZS_LEDGER_PATH").unwrap_or_else(|_| format!("{}/zs_verified_ledger.jsonl", home));

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--task" | "-t" if i + 1 < args.len() => {
                task = args[i + 1].clone();
                i += 1;
            }
            "--workspace" | "-w" if i + 1 < args.len() => {
                repo_dir = args[i + 1].clone();
                i += 1;
            }
            "--max-iters" | "-n" if i + 1 < args.len() => {
                if let Ok(n) = args[i + 1].parse::<usize>() {
                    max_iters = n.max(1);
                }
                i += 1;
            }
            "--step-timeout" if i + 1 < args.len() => {
                if let Ok(s) = args[i + 1].parse::<u64>() {
                    step_timeout_secs = s.max(10);
                }
                i += 1;
            }
            "--verify-ledger" => {
                verify_ledger = true;
            }
            "--no-redteam" => {
                redteam_tests = false;
            }
            _ => {}
        }
        i += 1;
    }
    Config {
        task,
        repo_dir,
        max_iters,
        step_timeout_secs,
        provider,
        plan_model,
        code_model,
        audit_model,
        ledger_path,
        verify_ledger,
        redteam_tests,
    }
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (idx, val) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[idx] = h[idx].wrapping_add(*val);
        }
    }
    h.iter().map(|w| format!("{:08x}", w)).collect()
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn extract_json_str(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{}\":\"", key);
    let start = line.find(&needle)? + needle.len();
    let mut out = String::new();
    let mut esc = false;
    for ch in line[start..].chars() {
        if esc {
            match ch {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            esc = false;
        } else if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

async fn verify_hash_chain(ledger_path: &str) -> Result<(), Box<dyn Error>> {
    let content = match fs::read_to_string(ledger_path).await {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("LEDGER EMPTY: no receipts recorded yet at {}", ledger_path);
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let mut expected_prev = "0".repeat(64);
    let mut count = 0usize;
    for (idx, raw_line) in content.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let prev = extract_json_str(line, "prev_hash").ok_or("Missing prev_hash")?;
        let entry = extract_json_str(line, "entry_hash").ok_or("Missing entry_hash")?;
        if prev != expected_prev {
            return Err(format!("TAMPER DETECTED at line {}: prev_hash mismatch", idx + 1).into());
        }
        let marker = ",\"entry_hash\":\"";
        let split_pos = line.rfind(marker).ok_or("Malformed entry_hash position")?;
        let payload = format!("{}}}", &line[..split_pos]);
        let recomputed = sha256_hex(payload.as_bytes());
        if recomputed != entry {
            return Err(
                format!("TAMPER DETECTED at line {}: payload hash mismatch", idx + 1).into(),
            );
        }
        expected_prev = entry;
        count += 1;
    }
    println!(
        "LEDGER VERIFIED: {} chained receipts intact (head={})",
        count,
        &expected_prev[..16]
    );
    Ok(())
}

async fn append_chained_receipt(
    ledger: &str,
    commit: &str,
    task: &str,
    iter: usize,
    passed: usize,
    artifact_sha256: &str,
) -> Result<String, Box<dyn Error>> {
    let prev_hash = match fs::read_to_string(ledger).await {
        Ok(txt) => txt
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .and_then(|last| extract_json_str(last, "entry_hash"))
            .unwrap_or_else(|| "0".repeat(64)),
        Err(_) => "0".repeat(64),
    };
    let ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let payload = format!(
        "{{\"ts\":{},\"prev_hash\":\"{}\",\"commit\":\"{}\",\"iteration\":{},\"passed_tests\":{},\"artifact_sha256\":\"{}\",\"task\":\"{}\"}}",
        ts, prev_hash, json_escape(commit), iter, passed, artifact_sha256, json_escape(task)
    );
    let entry_hash = sha256_hex(payload.as_bytes());
    let full_line = format!(
        "{},\"entry_hash\":\"{}\"}}\n",
        &payload[..payload.len() - 1],
        entry_hash
    );
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger)
        .await?;
    f.write_all(full_line.as_bytes()).await?;
    f.sync_all().await?;
    Ok(entry_hash)
}

async fn run_cmd(dir: &Path, program: &str, args: &[&str]) -> Result<String, Box<dyn Error>> {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .await?;
    if !out.status.success() {
        return Err(format!(
            "`{} {}` failed ({}): {}",
            program,
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

async fn init_rust_git_workspace(repo_dir: &str) -> Result<(), Box<dyn Error>> {
    let root = Path::new(repo_dir);
    fs::create_dir_all(root.join("src")).await?;
    if !root.join("Cargo.toml").exists() {
        fs::write(root.join("Cargo.toml"), REQUIRED_CARGO_TOML).await?;
    }
    if !root.join("src/lib.rs").exists() {
        fs::write(
            root.join("src/lib.rs"),
            "// Initialized by zs_orchestrator\n",
        )
        .await?;
    }
    if !root.join(".git").exists() {
        fs::write(root.join(".gitignore"), "/target\n").await?;
        run_cmd(root, "git", &["init", "-q"]).await?;
        run_cmd(root, "git", &["config", "user.email", "zs@termux.local"]).await?;
        run_cmd(
            root,
            "git",
            &["config", "user.name", "ZeroStack Orchestrator"],
        )
        .await?;
        run_cmd(root, "git", &["add", "-A"]).await?;
        run_cmd(root, "git", &["commit", "-q", "-m", "init workspace"]).await?;
    }
    Ok(())
}

async fn invoke_zerostack(
    work_dir: &Path,
    provider: &str,
    model: &str,
    mode_prefix: &str,
    instruction: &str,
    secs: u64,
) -> Result<String, Box<dyn Error>> {
    let base_url =
        env::var("OPENAI_BASE_URL").unwrap_or_else(|_| ["http://127.0.0.", "1:8080/v1"].concat());
    let api_key = env::var("OPENAI_API_KEY").unwrap_or_else(|_| "local-termux".to_string());
    let or_key = env::var("OPENROUTER_API_KEY").unwrap_or_else(|_| api_key.clone());
    let full_prompt = format!("{}\n\n{}", mode_prefix, instruction);
    let t0 = Instant::now();
    let fut = Command::new("zerostack")
        .current_dir(work_dir)
        .env("OPENAI_BASE_URL", &base_url)
        .env("OPENAI_API_KEY", &api_key)
        .env("OPENROUTER_API_KEY", &or_key)
        .args([
            "--provider",
            provider,
            "--model",
            model,
            "--no-context-files",
            "--accept-all",
            "--no-session",
            "-p",
            &full_prompt,
        ])
        .output();
    let out = timeout(Duration::from_secs(secs), fut)
        .await
        .map_err(|_| format!("zerostack timed out after {}s", secs))??;
    println!(
        "   -> finished in {:.1}s (exit={})",
        t0.elapsed().as_secs_f32(),
        out.status
    );
    if !out.status.success() {
        return Err(format!(
            "zerostack failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .into());
    }
    Ok(format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

fn extract_rust_block(out: &str) -> Option<String> {
    let mut best: Option<String> = None;
    let mut rest = out;
    while let Some(start) = rest.find("```rust") {
        let after = &rest[start + 7..];
        let body = after.split_once('\n').map(|(_, b)| b).unwrap_or(after);
        if let Some(end) = body.find("```") {
            let cand = body[..end].trim().to_string();
            if best.as_ref().map(|b| cand.len() > b.len()).unwrap_or(true) {
                best = Some(cand);
            }
            rest = &body[end + 3..];
        } else {
            break;
        }
    }
    best
}

fn parse_test_counts(stdout: &str) -> (usize, usize) {
    let mut passed = 0usize;
    let mut ignored = 0usize;
    for l in stdout.lines().filter(|l| l.contains("test result: ok.")) {
        if let Some(p) = l
            .split("ok.")
            .nth(1)
            .and_then(|r| r.split("passed").next())
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            passed += p;
        }
        if let Some(ig) = l
            .split("failed;")
            .nth(1)
            .and_then(|r| r.split("ignored").next())
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            ignored += ig;
        }
    }
    (passed, ignored)
}

async fn hash_code_tree(work_dir: &Path) -> Result<String, Box<dyn Error>> {
    let mut paths = Vec::new();
    let mut stack = vec![work_dir.join("src"), work_dir.join("tests")];
    while let Some(dir) = stack.pop() {
        if let Ok(mut rd) = fs::read_dir(&dir).await {
            while let Ok(Some(entry)) = rd.next_entry().await {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    paths.push(p);
                }
            }
        }
    }
    paths.sort();
    let mut buf = Vec::new();
    for p in paths {
        if let Ok(rel) = p.strip_prefix(work_dir) {
            buf.extend_from_slice(rel.to_string_lossy().as_bytes());
            buf.push(0);
        }
        buf.extend_from_slice(&fs::read(&p).await.unwrap_or_default());
        buf.push(0);
    }
    Ok(sha256_hex(&buf))
}

async fn verify_policy_and_cargo_gate(
    work_dir: &Path,
    expected_toml: &str,
    expected_redteam: Option<&str>,
    secs: u64,
) -> Result<(bool, usize, String), Box<dyn Error>> {
    let current_toml = fs::read_to_string(work_dir.join("Cargo.toml"))
        .await
        .unwrap_or_default();
    if current_toml != expected_toml {
        return Ok((false, 0, "=== POLICY FAIL ===\nCargo.toml modified; unsafe_code = \"forbid\" and dependencies are locked.".into()));
    }
    if work_dir.join("build.rs").exists() || work_dir.join(".cargo").exists() {
        return Ok((
            false,
            0,
            "=== POLICY FAIL ===\nbuild.rs and .cargo/ overrides are forbidden.".into(),
        ));
    }
    if let Some(req_rt) = expected_redteam {
        let cur_rt = fs::read_to_string(work_dir.join("tests/zs_redteam.rs"))
            .await
            .unwrap_or_default();
        if cur_rt != req_rt {
            return Ok((
                false,
                0,
                "=== POLICY FAIL ===\ntests/zs_redteam.rs was altered by coder agent.".into(),
            ));
        }
    }
    let lib_src = fs::read_to_string(work_dir.join("src/lib.rs"))
        .await
        .unwrap_or_default();
    if !["assert!(", "assert_eq!(", "assert_ne!("]
        .iter()
        .any(|m| lib_src.contains(m))
    {
        return Ok((false, 0, "=== POLICY FAIL ===\nUnit tests must contain real assertion macros (`assert!`, `assert_eq!`, `assert_ne!`).".into()));
    }
    let check_out = timeout(
        Duration::from_secs(secs),
        Command::new("cargo")
            .args(["check", "--lib", "--color", "never"])
            .current_dir(work_dir)
            .output(),
    )
    .await??;
    if !check_out.status.success() {
        return Ok((
            false,
            0,
            format!(
                "=== CARGO CHECK --LIB (FAIL) ===\n{}",
                String::from_utf8_lossy(&check_out.stderr)
            ),
        ));
    }
    let test_out = timeout(
        Duration::from_secs(secs),
        Command::new("cargo")
            .args(["test", "--color", "never"])
            .current_dir(work_dir)
            .output(),
    )
    .await??;
    let stdout_str = String::from_utf8_lossy(&test_out.stdout);
    let stderr_str = String::from_utf8_lossy(&test_out.stderr);
    let (passed, ignored) = parse_test_counts(&stdout_str);
    let test_ok = test_out.status.success() && passed > 0 && ignored == 0;
    let mut logs = format!(
        "=== CARGO TEST ({}, passed={}, ignored={}) ===\n{}\n{}",
        if test_ok { "PASS" } else { "FAIL" },
        passed,
        ignored,
        stdout_str,
        stderr_str
    );
    if !test_ok {
        if passed == 0 {
            logs.push_str("\n[GATE ERROR] At least 1 active #[test] is required.\n");
        }
        if ignored > 0 {
            logs.push_str("\n[GATE ERROR] #[ignore] tests are forbidden.\n");
        }
        return Ok((false, passed, logs));
    }
    let clippy_out = timeout(
        Duration::from_secs(secs),
        Command::new("cargo")
            .args([
                "clippy",
                "--all-targets",
                "--color",
                "never",
                "--",
                "-D",
                "warnings",
            ])
            .current_dir(work_dir)
            .output(),
    )
    .await??;
    let clippy_ok = clippy_out.status.success();
    logs.push_str(&format!(
        "\n=== CARGO CLIPPY ({}) ===\n{}",
        if clippy_ok { "PASS" } else { "FAIL" },
        String::from_utf8_lossy(&clippy_out.stderr)
    ));
    Ok((clippy_ok, passed, logs))
}

fn is_strictly_approved(audit_output: &str) -> bool {
    audit_output
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim() == "VERDICT_APPROVED")
        .unwrap_or(false)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let cfg = parse_args();
    if cfg.verify_ledger {
        return verify_hash_chain(&cfg.ledger_path).await;
    }

    init_rust_git_workspace(&cfg.repo_dir).await?;
    let root = Path::new(&cfg.repo_dir).canonicalize()?;
    let expected_toml = fs::read_to_string(root.join("Cargo.toml")).await?;

    println!("============================================================");
    println!("ZEROSTACK v2.0 ENTERPRISE PIPELINE (PLAN -> REDTEAM -> CODE -> GATE -> AUDIT)");
    println!(
        "Workspace : {} | Timeout: {}s/step",
        root.display(),
        cfg.step_timeout_secs
    );
    println!(
        "Provider  : {} | Models: plan={}, code={}, audit={}",
        cfg.provider, cfg.plan_model, cfg.code_model, cfg.audit_model
    );
    println!("============================================================\n");

    println!("[STAGE 1: ARCHITECT / PLAN]");
    let plan_output = invoke_zerostack(&root, &cfg.provider, &cfg.plan_model,
        "/prompt plan\nDo not modify files yet. Output exact Rust public API signatures (`pub struct`, `pub fn`), invariants, and edge-case test plan:", &cfg.task, cfg.step_timeout_secs).await?;
    let _ = run_cmd(&root, "git", &["reset", "--hard", "HEAD"]).await;

    let mut redteam_code: Option<String> = None;
    if cfg.redteam_tests {
        println!("\n[STAGE 2.5: RED-TEAM ADVERSARIAL TEST GENERATOR]");
        let rt_prompt = format!(
            "Task:\n{}\n\nAPI Plan:\n{}\n\nOutput ONLY a ```rust code block containing integration tests importing `zs_verified_crate::*` (boundary, capacity, empty/full, concurrency) using `assert!` / `assert_eq!`. Do not modify files.",
            cfg.task, plan_output);
        if let Ok(rt_out) = invoke_zerostack(
            &root,
            &cfg.provider,
            &cfg.audit_model,
            "/prompt plan",
            &rt_prompt,
            cfg.step_timeout_secs,
        )
        .await
        {
            let _ = run_cmd(&root, "git", &["reset", "--hard", "HEAD"]).await;
            if let Some(code) = extract_rust_block(&rt_out) {
                if ["assert!(", "assert_eq!(", "assert_ne!("]
                    .iter()
                    .any(|m| code.contains(m))
                {
                    println!(
                        "   -> locked independent red-team test suite ({} bytes)",
                        code.len()
                    );
                    redteam_code = Some(code);
                }
            }
        }
    }

    let mut repair_context = String::new();
    for iter in 1..=cfg.max_iters {
        println!(
            "\n=== ITERATION {}/{} (ISOLATED GIT WORKTREE) ===",
            iter, cfg.max_iters
        );
        let branch = format!("zs-iter-{}", iter);
        let wt_dir = root
            .parent()
            .ok_or("Invalid workspace parent")?
            .join(format!("zs_wt_{}", iter));
        let _ = fs::remove_dir_all(&wt_dir).await;
        let _ = run_cmd(&root, "git", &["worktree", "prune"]).await;
        run_cmd(
            &root,
            "git",
            &[
                "worktree",
                "add",
                "-B",
                &branch,
                wt_dir.to_str().ok_or("Non-UTF8 path")?,
            ],
        )
        .await?;

        type StepOutcome = Result<Option<(String, String, usize)>, Box<dyn Error>>;
        let step_res: StepOutcome = async {
            if let Some(ref rt) = redteam_code {
                fs::create_dir_all(wt_dir.join("tests")).await?;
                fs::write(wt_dir.join("tests/zs_redteam.rs"), rt).await?;
            }

            println!("[STAGE 2: CODER / IMPLEMENT]");
            let coder_instr = if iter == 1 {
                format!("Task:\n{}\n\nArchitecture Plan:\n{}\n\nRed-Team Integration Tests (`tests/zs_redteam.rs` — must compile and pass):\n{}\n\nWrite complete, non-stubbed `std`-only Rust code in `src/lib.rs` with zero `unsafe`, do NOT modify `Cargo.toml` or `tests/`, and include active `#[test]` unit tests.", cfg.task, plan_output, redteam_code.as_deref().unwrap_or("None"))
            } else {
                format!("Task:\n{}\n\nRed-Team Integration Tests (`tests/zs_redteam.rs`):\n{}\n\nPrevious Build & Audit Diagnostics:\n{}\n\nFix every compiler error, test failure, and security finding directly in `src/`.", cfg.task, redteam_code.as_deref().unwrap_or("None"), repair_context)
            };
            let before_lib = fs::read_to_string(wt_dir.join("src/lib.rs")).await.unwrap_or_default();
            let code_out = invoke_zerostack(&wt_dir, &cfg.provider, &cfg.code_model, "/prompt code", &coder_instr, cfg.step_timeout_secs).await?;
            let after_lib = fs::read_to_string(wt_dir.join("src/lib.rs")).await.unwrap_or_default();
            if after_lib == before_lib {
                if let Some(extracted) = extract_rust_block(&code_out) {
                    fs::write(wt_dir.join("src/lib.rs"), extracted).await?;
                    println!("   -> fallback: extracted ```rust block into src/lib.rs");
                }
            }

            println!("[STAGE 3: POLICY + REDTEAM + CARGO TEST + CLIPPY GATE]");
            let (build_ok, passed, build_logs) = verify_policy_and_cargo_gate(&wt_dir, &expected_toml, redteam_code.as_deref(), cfg.step_timeout_secs).await?;
            println!("   -> Cargo Gate: {} (tests passed: {})", if build_ok { "PASS" } else { "FAIL" }, passed);

            let (audit_ok, audit_output) = if !build_ok {
                println!("[STAGE 4: SKIPPED (Cargo Gate failed)]");
                (false, "Skipped security audit because Cargo Gate failed.".to_string())
            } else {
                println!("[STAGE 4: SECURITY & CONCURRENCY AUDITOR]");
                let audit_prompt = format!(
                    "Audit all Rust files in this workspace for panics (`.unwrap()`, `.expect()`, out-of-bounds indexing), integer overflow, lock poisoning, race conditions, and meaningful test assertions.\n\
                     Cargo Gate Status: PASS ({} tests passed)\n\
                     If there are ZERO critical/high issues and tests genuinely verify the requirements, make the VERY LAST LINE strictly:\n\
                     VERDICT_APPROVED\n\
                     Otherwise list each issue and end with:\n\
                     VERDICT_REJECTED", passed);
                let out = invoke_zerostack(&wt_dir, &cfg.provider, &cfg.audit_model, "/prompt review-security", &audit_prompt, cfg.step_timeout_secs).await?;
                let ok = is_strictly_approved(&out);
                println!("   -> Auditor Gate: {}", if ok { "APPROVED" } else { "CHANGES REQUESTED" });
                (ok, out)
            };

            run_cmd(&wt_dir, "git", &["add", "-A"]).await?;
            let _ = run_cmd(&wt_dir, "git", &["commit", "-q", "-m", &format!("iter-{} build={} audit={}", iter, build_ok, audit_ok)]).await;

            if build_ok && audit_ok {
                let artifact_hash = hash_code_tree(&wt_dir).await?;
                run_cmd(&root, "git", &["merge", "--ff-only", &branch]).await?;
                let commit_sha = run_cmd(&root, "git", &["rev-parse", "HEAD"]).await?;
                Ok(Some((commit_sha, artifact_hash, passed)))
            } else {
                repair_context = format!("{}\n\n=== DIAGNOSTICS ===\n{}", build_logs, audit_output);
                Ok(None)
            }
        }.await;

        let _ = run_cmd(
            &root,
            "git",
            &[
                "worktree",
                "remove",
                "--force",
                wt_dir.to_str().unwrap_or(""),
            ],
        )
        .await;
        let _ = run_cmd(&root, "git", &["worktree", "prune"]).await;

        if let Some((commit_sha, artifact_hash, passed)) = step_res? {
            let entry_hash = append_chained_receipt(
                &cfg.ledger_path,
                &commit_sha,
                &cfg.task,
                iter,
                passed,
                &artifact_hash,
            )
            .await?;
            let bundle = format!(
                "{{\"version\":\"2.0\",\"commit\":\"{}\",\"artifact_sha256\":\"{}\",\"ledger_entry_hash\":\"{}\",\"iteration\":{},\"passed_tests\":{},\"redteam_locked\":{},\"policy\":{{\"unsafe_code\":\"forbid\",\"clippy_deny_warnings\":true}}}}\n",
                json_escape(&commit_sha), artifact_hash, entry_hash, iter, passed, redteam_code.is_some()
            );
            fs::write(root.join("zs_audit_bundle.json"), bundle).await?;
            println!(
                "\n=== CONSENSUS VERIFIED & MERGED INTO `{}` ===",
                root.display()
            );
            println!(
                "Commit     : {} | Artifact SHA-256: {}",
                commit_sha, artifact_hash
            );
            println!("Chain Hash : {} (verified via --verify-ledger)", entry_hash);
            println!("CI Bundle  : {}/zs_audit_bundle.json", root.display());
            return Ok(());
        }
    }
    println!("\n=== MAX ITERATIONS REACHED ===");
    println!(
        "Inspect candidate branches (`git branch -a`) inside `{}`.",
        root.display()
    );
    Ok(())
}
