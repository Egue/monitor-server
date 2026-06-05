use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::process::Command;
use std::time::Duration;
use sysinfo::{CpuExt, DiskExt, System, SystemExt};
use tokio::time;

// ─── Configuración (valores por defecto — se sobreescriben desde .env) ───────

const CPU_THRESHOLD: f32 = 80.0;
const RAM_THRESHOLD: f64 = 90.0;
const DISK_THRESHOLD: f64 = 85.0;
const CHECK_INTERVAL_SECS: u64 = 300; // 5 minutos

// Debian/Ubuntu: /var/log/auth.log
// RHEL/CentOS:   /var/log/secure
const AUTH_LOG_PATH: &str = "/var/log/auth.log";

// ─── Config cargada desde .env ───────────────────────────────────────────────

struct Config {
    telegram_token: String,
    telegram_chat_id: String,
}

impl Config {
    fn load() -> Self {
        // Carga el .env si existe (no falla si no está)
        let _ = dotenvy::dotenv();

        let telegram_token = env::var("TELEGRAM_BOT_TOKEN").unwrap_or_else(|_| {
            eprintln!("❌ Variable TELEGRAM_BOT_TOKEN no encontrada en .env ni en entorno");
            std::process::exit(1);
        });

        let telegram_chat_id = env::var("TELEGRAM_CHAT_ID").unwrap_or_else(|_| {
            eprintln!("❌ Variable TELEGRAM_CHAT_ID no encontrada en .env ni en entorno");
            std::process::exit(1);
        });

        Self { telegram_token, telegram_chat_id }
    }
}

// ─── Telegram (usando curl del sistema) ──────────────────────────────────────

fn send_telegram(config: &Config, message: &str) {
    let url = format!(
        "https://api.telegram.org/bot{}/sendMessage",
        config.telegram_token
    );

    let body = serde_json::json!({
        "chat_id": config.telegram_chat_id,
        "text": message,
        "parse_mode": "HTML"
    });

    let _ = Command::new("curl")
        .args([
            "-s",
            "-X", "POST",
            &url,
            "-H", "Content-Type: application/json",
            "-d", &body.to_string(),
        ])
        .output();
}

// ─── Estructuras ─────────────────────────────────────────────────────────────

struct Monitor {
    config: Config,
    hostname: String,
    last_log_pos: u64,
    seen_ssh_sessions: HashSet<String>,
}

// ─── Monitor de recursos ─────────────────────────────────────────────────────

fn check_resources(monitor: &Monitor, sys: &System) {
    let cpu = sys.global_cpu_info().cpu_usage();
    if cpu > CPU_THRESHOLD {
        let msg = format!(
            "🔥 <b>[{}] CPU ALTA</b>\nUso: <code>{:.1}%</code> (umbral {}%)",
            monitor.hostname, cpu, CPU_THRESHOLD as u32
        );
        send_telegram(&monitor.config, &msg);
    }

    let ram_total = sys.total_memory() as f64;
    let ram_used = sys.used_memory() as f64;
    if ram_total > 0.0 {
        let ram_pct = (ram_used / ram_total) * 100.0;
        if ram_pct > RAM_THRESHOLD {
            let msg = format!(
                "🧠 <b>[{}] RAM ALTA</b>\nUso: <code>{:.1}%</code> ({} MB / {} MB)",
                monitor.hostname,
                ram_pct,
                (ram_used / 1024.0 / 1024.0) as u64,
                (ram_total / 1024.0 / 1024.0) as u64
            );
            send_telegram(&monitor.config, &msg);
        }
    }

    for disk in sys.disks() {
        let total = disk.total_space() as f64;
        let available = disk.available_space() as f64;
        if total > 0.0 {
            let used_pct = ((total - available) / total) * 100.0;
            if used_pct > DISK_THRESHOLD {
                let name = disk.name().to_string_lossy();
                let msg = format!(
                    "💾 <b>[{}] DISCO CASI LLENO</b>\n\
                    Unidad: <code>{}</code>\n\
                    Uso: <code>{:.1}%</code> ({:.0} GB libres de {:.0} GB)",
                    monitor.hostname,
                    name,
                    used_pct,
                    available / 1024.0 / 1024.0 / 1024.0,
                    total / 1024.0 / 1024.0 / 1024.0
                );
                send_telegram(&monitor.config, &msg);
            }
        }
    }
}

// ─── Monitor de SSH ───────────────────────────────────────────────────────────

fn check_ssh_logs(monitor: &mut Monitor) {
    let Ok(mut file) = fs::File::open(AUTH_LOG_PATH) else {
        eprintln!("⚠️  No se puede leer {AUTH_LOG_PATH} (ejecuta con sudo)");
        return;
    };

    let _ = file.seek(SeekFrom::Start(monitor.last_log_pos));
    let reader = BufReader::new(&file);
    let new_lines: Vec<String> = reader.lines().map_while(Result::ok).collect();

    if let Ok(meta) = fs::metadata(AUTH_LOG_PATH) {
        monitor.last_log_pos = meta.len();
    }

    for line in &new_lines {
        // Login exitoso
        if line.contains("sshd") && line.contains("Accepted") {
            let user = extract_between(line, "for ", " from").unwrap_or("?");
            let ip   = extract_between(line, "from ", " port").unwrap_or("?");
            let key  = format!("{user}@{ip}");

            if !monitor.seen_ssh_sessions.contains(&key) {
                monitor.seen_ssh_sessions.insert(key);
                let msg = format!(
                    "🔑 <b>[{}] LOGIN SSH</b>\n\
                    Usuario: <code>{}</code>\n\
                    IP: <code>{}</code>\n\
                    Hora: <code>{}</code>",
                    monitor.hostname, user, ip, current_time()
                );
                send_telegram(&monitor.config, &msg);
            }
        }

        // Intento fallido
        if line.contains("sshd")
            && (line.contains("Failed password")
                || line.contains("Invalid user")
                || line.contains("authentication failure"))
        {
            let user = extract_between(line, "for ", " from")
                .or_else(|| extract_between(line, "invalid user ", " from"))
                .unwrap_or("?");
            let ip = extract_between(line, "from ", " port").unwrap_or("?");

            let msg = format!(
                "🚨 <b>[{}] INTENTO SSH FALLIDO</b>\n\
                Usuario: <code>{}</code>\n\
                IP: <code>{}</code>\n\
                Hora: <code>{}</code>",
                monitor.hostname, user, ip, current_time()
            );
            send_telegram(&monitor.config, &msg);
        }
    }
}

// ─── Monitor de servicios ─────────────────────────────────────────────────────

fn check_services(monitor: &Monitor) {
    let services = ["nginx", "postgresql", "mysql", "redis", "docker"];

    for service in &services {
        let output = Command::new("systemctl")
            .args(["is-active", service])
            .output();

        if let Ok(out) = output {
            let status = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if status == "failed" || status == "deactivating" {
                let msg = format!(
                    "⚠️ <b>[{}] SERVICIO CAÍDO</b>\n\
                    Servicio: <code>{}</code>\n\
                    Estado: <code>{}</code>",
                    monitor.hostname, service, status
                );
                send_telegram(&monitor.config, &msg);
            }
        }
    }
}

// ─── Helpers ─────────────────────────────────────────────────────────────────

fn extract_between<'a>(text: &'a str, after: &str, before: &str) -> Option<&'a str> {
    let start = text.find(after)? + after.len();
    let end   = text[start..].find(before)? + start;
    Some(text[start..end].trim())
}

fn current_time() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d %H:%M:%S")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "?".into())
}

// ─── Main ─────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() {
    let config = Config::load();

    let mut sys = System::new_all();
    sys.refresh_all();

    let hostname = sys.host_name().unwrap_or("servidor".into());

    let startup = format!(
        "✅ <b>Sentinel iniciado</b>\n\
        Host: <code>{}</code>\n\
        OS: <code>{}</code>\n\
        Intervalo: cada {} min\n\
        Monitoreando: SSH, CPU, RAM, Disco, Servicios",
        hostname,
        sys.long_os_version().unwrap_or("Linux".into()),
        CHECK_INTERVAL_SECS / 60
    );
    send_telegram(&config, &startup);
    println!("🚀 Sentinel corriendo en {hostname} — revisando cada {} min", CHECK_INTERVAL_SECS / 60);

    let mut monitor = Monitor {
        config,
        hostname,
        last_log_pos: 0,
        seen_ssh_sessions: HashSet::new(),
    };

    if let Ok(meta) = fs::metadata(AUTH_LOG_PATH) {
        monitor.last_log_pos = meta.len();
    }

    let mut interval = time::interval(Duration::from_secs(CHECK_INTERVAL_SECS));

    loop {
        interval.tick().await;
        sys.refresh_all();

        check_ssh_logs(&mut monitor);
        check_resources(&monitor, &sys);
        check_services(&monitor);
    }
}