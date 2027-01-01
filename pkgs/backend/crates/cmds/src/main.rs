//! `backend` binary — clap dispatch only, logic lives in the library.
//!
//! Same shape as `opsense-rs/crates/opsense/src/main.rs`: `Cli` +
//! `Commands` here, each arm delegates to a `cmds::` module
//! ([`cmds::serve::run`], [`cmds::token::run`]) and exits non-zero with
//! the error on stderr when the arm fails.
//!
//! A subcommand is required: bare `backend` prints help and exits.
//! The old positional-socket invocation (`backend /var/run/backend.sock`,
//! previously used by supervisord) is gone — use
//! `backend server --sock /var/run/backend.sock`.

use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "backend",
    version = env!("CARGO_PKG_VERSION"),
    about = "LazyCat public backend: tenant API server + offline token helpers"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run the public listener: UDS + loopback TCP, tenant routes.
    ///
    /// Socket/TCP default to `PUBLIC_SOCK` / `PUBLIC_TCP` env, then
    /// `/var/run/backend.sock` / `127.0.0.1:8080`; the flags override env.
    /// All other boot knobs (`DATA_DIR`, `BUNDLE_FILE`, …) stay env-driven,
    /// see `docs/08 §2`.
    Server {
        /// Public Unix socket path (default `$PUBLIC_SOCK` or
        /// `/var/run/backend.sock`).
        #[arg(long, value_name = "PATH")]
        sock: Option<PathBuf>,
        /// Loopback TCP bind (default `$PUBLIC_TCP` or `127.0.0.1:8080`).
        #[arg(long)]
        public_tcp: Option<SocketAddr>,
    },

    /// Write the tenant bundle (`BUNDLE_FILE`, default
    /// `/var/lib/lazycat/bundle.json`) from Postgres.
    ///
    /// On-demand helper: `backend server` already generates the bundle on
    /// first start before binding its socket, so Astro/nginx never serve a
    /// host → tenant map that is missing or stale. Requires `DB_DSN`
    /// (or legacy `DATABASE_URL`) and a reachable Postgres; exits non-zero
    /// and writes nothing when the database is unreachable.
    Bundle {
        /// Write the bundle from Postgres (`generate`).
        #[command(subcommand)]
        action: BundleAction,
    },

    /// Encrypt/decrypt helpers cho `sys_token_map`.
    ///
    /// Encrypt 1 lần với master key hiện tại → in ra hex blob định dạng
    /// Postgres bytea literal (`\xHEXHEX...`) để copy thẳng vào file SQL.
    /// Decrypt ngược lại để verify seed đã paste đúng.
    ///
    /// `MASTER_KEY` phải là key 32 byte — lấy từ env. AAD là
    /// `"{tenant_id}:{service}"` giống `TokenStore`, nên blob sinh ra ở
    /// đây server mở trực tiếp.
    ///
    /// Ví dụ sinh seed:
    ///   MASTER_KEY=<32 byte> backend token encrypt --tenant-id 1 --service telegram "service-token-plaintext"
    ///   → \x6247bda5…   (paste vào file SQL seed)
    ///
    /// Verify seed đã paste đúng:
    ///   MASTER_KEY=<32 byte> backend token decrypt --tenant-id 1 --service telegram "\x6247bda5…"
    ///   → service-token-plaintext
    Token {
        #[command(subcommand)]
        action: TokenAction,
    },

    /// Device key auth helpers (enroll, status, rotate, call, sign).
    Device {
        #[command(subcommand)]
        action: DeviceAction,
    },
}

#[derive(Subcommand, Debug)]
enum DeviceAction {
    /// Sinh khóa cục bộ, bắt đầu ghép cặp, chờ admin duyệt rồi lưu credential.
    Enroll {
        /// Server URL (vd. `https://findaily.vn`).
        #[arg(long)]
        server: String,
        /// Tên thiết bị hiển thị cho admin.
        #[arg(long)]
        name: String,
        /// Đường dẫn credential (mặc định `~/.config/lazycat/device.json`).
        #[arg(long)]
        credential: Option<PathBuf>,
        /// Khoảng poll (giây).
        #[arg(long, default_value_t = 5)]
        interval: u64,
    },
    /// In trạng thái credential hiện tại.
    Status {
        #[arg(long)]
        credential: Option<PathBuf>,
    },
    /// Xoay khóa thủ công.
    Rotate {
        #[arg(long)]
        credential: Option<PathBuf>,
    },
    /// Chạy nền, tự rotate khi tới `refresh_at`.
    AutoRotate {
        #[arg(long)]
        credential: Option<PathBuf>,
        #[arg(long, default_value_t = 60)]
        interval_secs: u64,
    },
    /// Gửi HTTP request đã ký device.
    Call {
        #[arg(long)]
        credential: Option<PathBuf>,
        #[arg(long, default_value = "GET")]
        method: String,
        /// Path + query (vd. `/api/findaily/v2/investing/symbols`).
        #[arg(long)]
        path: String,
        /// Body JSON (tuỳ chọn).
        #[arg(long)]
        body: Option<String>,
    },
    /// In các header đã ký để script ngoài dùng.
    Sign {
        #[arg(long)]
        credential: Option<PathBuf>,
        #[arg(long, default_value = "GET")]
        method: String,
        #[arg(long)]
        path: String,
        #[arg(long)]
        body: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
enum BundleAction {
    /// Read every active tenant from Postgres (`sys_tenant`) and write the
    /// bundle (`BUNDLE_FILE`, default `/var/lib/lazycat/bundle.json`).
    ///
    /// Exits non-zero and writes nothing when the database is unreachable, so
    /// the supervisor retries instead of starting nginx/Astro on a stale map.
    Generate {
        /// Override the output path (default `$BUNDLE_FILE`).
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum TokenAction {
    /// Mã hoá plaintext thành blob `\xHEX` cho `sys_token_map.token`.
    Encrypt {
        /// Tenant sở hữu token (một nửa của AAD).
        #[arg(long)]
        tenant_id: i64,
        /// Service sở hữu token (một nửa còn lại của AAD).
        #[arg(long)]
        service: String,
        /// Plaintext cần mã hoá.
        payload: String,
    },
    /// Giải mã blob `\xHEX` (hoặc hex trần) về plaintext.
    Decrypt {
        /// Tenant sở hữu token (một nửa của AAD).
        #[arg(long)]
        tenant_id: i64,
        /// Service sở hữu token (một nửa còn lại của AAD).
        #[arg(long)]
        service: String,
        /// Blob `\xHEX` hoặc hex trần.
        payload: String,
    },
}

#[actix_web::main]
async fn main() -> Result<(), Box<dyn Error>> {
    match Cli::parse().command {
        Commands::Server { sock, public_tcp } => {
            if let Err(e) = cmds::serve::run(sock, public_tcp).await {
                eprintln!("server error: {e}");
                std::process::exit(1);
            }
        }
        Commands::Bundle {
            action: BundleAction::Generate { out },
        } => {
            if let Err(e) = cmds::bundle::run(out.as_ref()).await {
                eprintln!("bundle generate error: {e}");
                std::process::exit(1);
            }
        }
        Commands::Token {
            action:
                TokenAction::Encrypt {
                    tenant_id,
                    service,
                    payload,
                },
        } => run_token(tenant_id, &service, "encrypt", &payload),
        Commands::Token {
            action:
                TokenAction::Decrypt {
                    tenant_id,
                    service,
                    payload,
                },
        } => run_token(tenant_id, &service, "decrypt", &payload),
        Commands::Device { action } => {
            let result = match action {
                DeviceAction::Enroll {
                    server,
                    name,
                    credential,
                    interval,
                } => {
                    cmds::device::enroll(cmds::device::EnrollArgs {
                        server,
                        name,
                        credential,
                        interval_secs: interval,
                    })
                    .await
                }
                DeviceAction::Status { credential } => cmds::device::status(credential),
                DeviceAction::Rotate { credential } => cmds::device::rotate(credential).await,
                DeviceAction::AutoRotate {
                    credential,
                    interval_secs,
                } => cmds::device::auto_rotate(credential, interval_secs).await,
                DeviceAction::Call {
                    credential,
                    method,
                    path,
                    body,
                } => {
                    let bytes = body.unwrap_or_default().into_bytes();
                    cmds::device::call(credential, &method, &path, &bytes).await
                }
                DeviceAction::Sign {
                    credential,
                    method,
                    path,
                    body,
                } => {
                    let bytes = body.unwrap_or_default().into_bytes();
                    cmds::device::sign(credential, &method, &path, &bytes)
                }
            };
            if let Err(e) = result {
                eprintln!("device error: {e}");
                std::process::exit(1);
            }
        }
    }
    Ok(())
}

fn run_token(tenant_id: i64, service: &str, action: &str, payload: &str) {
    let master_key = std::env::var("MASTER_KEY").unwrap_or_default();
    if let Err(e) = cmds::token::run(&master_key, tenant_id, service, action, payload) {
        eprintln!("token error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lệnh CLI phải parse được mà không cần server/DB. Nếu đổi tên/cờ mà
    /// quên đổi supervisord/script thì chết ở đây chứ không phải lúc chạy.
    #[test]
    fn cli_subcommands_parse() {
        for args in [
            vec!["backend", "server"],
            vec!["backend", "server", "--sock", "/var/run/backend.sock"],
            vec!["backend", "server", "--public-tcp", "127.0.0.1:8081"],
            vec!["backend", "bundle", "generate"],
            vec!["backend", "bundle", "generate", "--out", "/tmp/bundle.json"],
            vec![
                "backend",
                "token",
                "encrypt",
                "--tenant-id",
                "1",
                "--service",
                "telegram",
                "s3cr3t",
            ],
            vec![
                "backend",
                "token",
                "decrypt",
                "--tenant-id",
                "1",
                "--service",
                "telegram",
                "\\xdeadbeef",
            ],
        ] {
            Cli::try_parse_from(&args).unwrap_or_else(|e| panic!("{args:?} không parse: {e}"));
        }
    }

    /// Không có subcommand là lỗi (chủ đích: bỏ invocation cũ
    /// `backend <sock>`), không phải chạy server mặc định.
    #[test]
    fn missing_subcommand_is_an_error() {
        assert!(Cli::try_parse_from(["backend"]).is_err());
    }

    /// Socket path vị trí trần không còn được chấp nhận như lệnh ngầm.
    #[test]
    fn bare_socket_path_is_not_a_subcommand() {
        assert!(Cli::try_parse_from(["backend", "/var/run/backend.sock"]).is_err());
    }
}
