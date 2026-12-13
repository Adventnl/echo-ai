use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use axum_server::tls_rustls::RustlsConfig;
use clap::Args;
use echo_protocol::dot::TLS_NAME;
use rusqlite::{Connection, OptionalExtension, params};
use rustls::{
    RootCertStore,
    client::{WebPkiServerVerifier, danger::ServerCertVerifier},
};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime, pem::PemObject};
use serde_json::{Map, Value};
use tempfile::NamedTempFile;

use super::{Log, insert_log, read_only};
use crate::ring::{Phase, normalize};

#[derive(Args)]
pub struct Import {
    #[arg(long)]
    pub database: PathBuf,
    #[arg(long)]
    pub tls_directory: PathBuf,
    #[arg(long)]
    pub ring_database: PathBuf,
    #[arg(long)]
    pub device_id: Option<String>,
}

pub async fn tls(cert: Vec<u8>, key: Vec<u8>) -> Result<RustlsConfig> {
    RustlsConfig::from_pem(cert, key)
        .await
        .context("invalid device certificate or key")
}

pub async fn import_dot(path: &Path, args: Import) -> Result<()> {
    let cert = fs::read(args.tls_directory.join("server.pem"))?;
    let key = fs::read(args.tls_directory.join("server.key"))?;
    let ca = CertificateDer::from_pem_file(args.tls_directory.join("ca.pem"))?;
    let mut roots = RootCertStore::empty();
    roots.add(ca)?;
    let verifier = WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        rustls::crypto::CryptoProvider::get_default()
            .context("TLS unavailable")?
            .clone(),
    )
    .build()?;
    verifier
        .verify_server_cert(
            &CertificateDer::from_pem_slice(&cert)?,
            &[],
            &ServerName::try_from(TLS_NAME)?,
            &[],
            UnixTime::now(),
        )
        .context("the device certificate does not validate against the imported CA")?;
    tls(cert.clone(), key.clone()).await?;
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || copy(&path, args, cert, key)).await?
}

fn copy(path: &Path, args: Import, cert: Vec<u8>, key: Vec<u8>) -> Result<()> {
    ensure!(!path.exists(), "controller state already exists");
    let mut source = read_only(&args.database)?;
    let snapshot = source.transaction()?;
    let (id, label, firmware, token, config, sections) = {
        let mut statement = snapshot.prepare(
            "SELECT device_id, coalesce(label, ''), firmware_ver, token, config, config_sections
             FROM devices WHERE approved = 1 AND token_confirmed_at IS NOT NULL
             AND (?1 IS NULL OR device_id = ?1)",
        )?;
        let mut rows = statement.query([args.device_id])?;
        let row = rows
            .next()?
            .context("no matching approved Dot with confirmed TLS pairing")?;
        let fields = (
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
        );
        ensure!(
            rows.next()?.is_none(),
            "multiple paired devices; pass --device-id"
        );
        fields
    };
    ensure!(
        !id.is_empty() && !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_graphic()),
        "invalid pairing record"
    );
    let global = legacy_setting(&snapshot, "global_device_config")?
        .context("missing legacy device settings")?;
    let off = legacy_setting(&snapshot, "wake_word_off")?.unwrap_or_else(|| "[]".into());
    let config = effective(
        &global,
        &config,
        &sections,
        !serde_json::from_str::<Vec<String>>(&off)?.contains(&id),
    )?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let staged = NamedTempFile::new_in(parent)?;
    let mut target = Connection::open(staged.path())?;
    let transaction = target.transaction()?;
    transaction.execute_batch(include_str!("schema.sql"))?;
    transaction.execute(
        "INSERT INTO dot VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            label,
            firmware,
            token,
            serde_json::to_string(&config)?,
            cert,
            key
        ],
    )?;
    copy_palettes(&args.ring_database, &id, &transaction)?;
    copy_logs(&snapshot, &transaction, &id)?;
    transaction.commit()?;
    target.close().map_err(|(_, error)| error)?;
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(path)
        .context("publish controller state")?;
    Ok(())
}

fn legacy_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM system_config WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?)
}

fn copy_palettes(path: &Path, id: &str, target: &Connection) -> Result<()> {
    let source = read_only(path)?;
    let mut statement = source.prepare("SELECT phase, colors FROM palettes WHERE device = ?1")?;
    let mut rows = statement.query([id])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        let colors: String = row.get(1)?;
        ensure!(
            Phase::ALL.iter().any(|phase| phase.name() == name),
            "invalid legacy ring phase"
        );
        let colors = normalize(colors.split_whitespace().map(str::to_owned).collect())
            .context("invalid legacy ring palette")?;
        target.execute(
            "INSERT INTO palettes VALUES (?1, ?2)",
            params![name, colors.join(" ")],
        )?;
    }
    Ok(())
}

fn copy_logs(source: &Connection, target: &Connection, id: &str) -> Result<()> {
    let mut statement = source.prepare(
        "SELECT ts, level, source, message FROM
        (SELECT ts, level, source, message, id FROM device_logs WHERE device_id = ?1 ORDER BY ts DESC, id DESC LIMIT 2000)
        ORDER BY ts, id"
    )?;
    let mut rows = statement.query([id])?;
    while let Some(row) = rows.next()? {
        let ts: i64 = row.get(0)?;
        insert_log(
            target,
            Log {
                ts,
                level: row.get(1)?,
                source: row.get(2)?,
                message: row.get(3)?,
            },
        )?;
    }
    Ok(())
}

fn effective(
    global: &str,
    local: &str,
    sections: &str,
    wake_enabled: bool,
) -> Result<Map<String, Value>> {
    let mut global: Map<String, Value> = serde_json::from_str(global)?;
    let local: Map<String, Value> = serde_json::from_str(local)?;
    let sections: Vec<String> = serde_json::from_str(sections)?;
    let mut config = Map::new();
    for (section, keys) in SETTINGS {
        for key in keys.split_ascii_whitespace() {
            let value = sections
                .iter()
                .any(|name| name == section)
                .then(|| local.get(key))
                .flatten()
                .cloned()
                .or_else(|| global.remove(key));
            if let Some(value) = value {
                config.insert(key.into(), value);
            }
        }
    }
    if let Some(level) = local
        .get("startupVolume")
        .or_else(|| global.get("startupVolume"))
    {
        config.insert("startupVolume".into(), level.clone());
    }
    config.insert("wakeWordEnabled".into(), wake_enabled.into());
    config.insert("saveUtterances".into(), false.into());
    config.insert("wakeClipCapture".into(), false.into());
    Ok(config)
}

const SETTINGS: &[(&str, &str)] = &[
    (
        "playback",
        "eqBands eqLoudness duckDb responseLevel limiterEnabled limiterThreshold limiterRelease bassGuardEnabled bassGuardDb streamReply volumeButtonSound",
    ),
    (
        "wakeword",
        "owwModel owwThreshold owwSpeexNs bargeInEnabled bargeInThreshold wakeArbitrationMs owwOnDevice wakeSound wakeSoundLevel",
    ),
    (
        "microphones",
        "adcMicpga adcDigitalGain micGainDb beamformingEnabled beamAngle wakeMic aecEnabled aecDelayMs aecTailMs aecRefSource nsAsr",
    ),
    (
        "ring",
        "ledScene ledListenColor ledThinkColor remoteVolumeArc meterAttack meterDecay meterFloor meterGamma meterRef meterCurve",
    ),
    (
        "advanced",
        "agcEnabled vadThreshold vadSpeechMs vadSilenceMs",
    ),
];
