use std::{fs, path::PathBuf, process::Command};

use anyhow::{Result, ensure};
use echo_protocol::dot::TLS_NAME;
use rusqlite::{Connection, params};
use rustls::{ClientConfig, RootCertStore};
use rustls_pki_types::{CertificateDer, pem::PemObject};
use tempfile::TempDir;

use crate::store::Import;

pub const ID: &str = "fixture-dot";
pub const LINK_TOKEN: &str = "synthetic-dot-link-token-0000000";
pub const VOICE_TOKEN: &str = "synthetic-core-test-token-000000";

pub struct Fixture(TempDir);

impl Fixture {
    pub fn new() -> Result<Self> {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let fixture = Self(tempfile::tempdir()?);
        fixture.pki()?;
        let legacy = Connection::open(fixture.file("legacy.sqlite3"))?;
        legacy.execute_batch(include_str!("legacy.sql"))?;
        legacy.execute(
            "UPDATE devices SET token = ?1 WHERE device_id = ?2",
            params![LINK_TOKEN, ID],
        )?;
        let ring = Connection::open(fixture.file("ring.sqlite3"))?;
        ring.execute_batch("CREATE TABLE palettes(device TEXT, phase TEXT, colors TEXT);")?;
        ring.execute(
            "INSERT INTO palettes VALUES (?1, 'listening', '#00ABCD')",
            [ID],
        )?;
        Ok(fixture)
    }

    fn pki(&self) -> Result<()> {
        let extensions = format!("subjectAltName=DNS:{TLS_NAME}\nextendedKeyUsage=serverAuth\n");
        fs::write(self.file("leaf.ext"), extensions)?;
        self.openssl(&[
            "req",
            "-new",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-sha256",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=Test Dot CA",
            "-keyout",
            "ca.key",
            "-out",
            "ca.pem",
        ])?;
        self.openssl(&[
            "req",
            "-new",
            "-newkey",
            "rsa:2048",
            "-sha256",
            "-nodes",
            "-subj",
            "/CN=Test Dot controller",
            "-keyout",
            "server.key",
            "-out",
            "server.csr",
        ])?;
        self.openssl(&[
            "x509",
            "-req",
            "-sha256",
            "-days",
            "1",
            "-set_serial",
            "1",
            "-extfile",
            "leaf.ext",
            "-in",
            "server.csr",
            "-CA",
            "ca.pem",
            "-CAkey",
            "ca.key",
            "-out",
            "server.pem",
        ])?;
        Ok(())
    }

    fn openssl(&self, args: &[&str]) -> Result<()> {
        let output = Command::new("openssl")
            .args(args)
            .current_dir(self.0.path())
            .output()?;
        ensure!(
            output.status.success(),
            "fixture certificate: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(())
    }

    pub fn import(&self) -> Import {
        Import {
            database: self.file("legacy.sqlite3"),
            ring_database: self.file("ring.sqlite3"),
            tls_directory: self.0.path().into(),
            device_id: Some(ID.into()),
        }
    }

    pub fn state(&self) -> PathBuf {
        self.file("controller.sqlite3")
    }

    pub fn client_tls(&self) -> Result<ClientConfig> {
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from_pem_file(self.file("ca.pem"))?)?;
        Ok(ClientConfig::builder_with_provider(
            rustls::crypto::CryptoProvider::get_default()
                .unwrap()
                .clone(),
        )
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth())
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
}
