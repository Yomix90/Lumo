use crate::engine::local;
use anyhow::{ensure, Result};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

pub(crate) struct Ticket {
    pub key: [u8; 32],
    pub since: Instant,
}
impl Ticket {
    pub fn active(&self) -> bool {
        self.since.elapsed() < Duration::from_secs(120)
    }
}
pub(crate) fn parse_ticket(input: &str) -> Result<(Vec<Ipv4Addr>, [u8; 32])> {
    ensure!(input.is_ascii() && input.len() <= 230, "QR invalide");
    let (list, hex) = input
        .strip_prefix("LUMO2:")
        .and_then(|s| s.split_once(':'))
        .ok_or_else(|| anyhow::anyhow!("QR invalide"))?;
    ensure!(hex.len() == 64, "QR invalide");
    let mut key = [0u8; 32];
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)?;
    }
    let hosts = list
        .split(',')
        .map(str::parse)
        .collect::<Result<Vec<Ipv4Addr>, _>>()?;
    ensure!(
        (1..=8).contains(&hosts.len()) && hosts.iter().all(|a| local(*a)),
        "Adresse invalide"
    );
    Ok((hosts, key))
}
pub fn read_qr(y: &[u8], w: usize, h: usize) -> Option<String> {
    if w < 48 || h < 48 || w > 2048 || h > 2048 || w * h > y.len() {
        return None;
    }
    std::panic::catch_unwind(|| {
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, row| y[row * w + x]);
        img.detect_grids()
            .iter()
            .filter_map(|g| g.decode().ok())
            .map(|(_, s)| s)
            .find(|s| parse_ticket(s).is_ok())
    })
    .ok()
    .flatten()
}
#[cfg(windows)]
pub fn qr_matrix(s: &str) -> Result<Vec<String>> {
    let qr = qrcode::QrCode::new(s.as_bytes()).map_err(|_| anyhow::anyhow!("QR impossible"))?;
    let n = qr.width();
    Ok((0..n)
        .map(|y| {
            (0..n)
                .map(|x| {
                    if qr[(x, y)] == qrcode::Color::Dark {
                        '1'
                    } else {
                        '0'
                    }
                })
                .collect()
        })
        .collect())
}
