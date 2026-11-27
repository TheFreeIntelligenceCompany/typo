//! Classic ZIP records and raw DEFLATE streams used by Pi bug reports.
use crate::Error;
use miniz_oxide::{
    MZFlush, MZStatus,
    deflate::{
        core::{CompressorOxide, create_comp_flags_from_zip_params},
        stream::deflate,
    },
};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

const CRC_TABLE: [u32; 256] = {
    let mut result = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            bit += 1;
        }
        result[i] = crc;
        i += 1;
    }
    result
};

fn timestamp() -> (u16, u16) {
    #[cfg(unix)]
    let local = std::process::Command::new("/bin/date")
        .arg("+%Y-%m-%dT%H:%M:%S")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok());
    #[cfg(windows)]
    let local = Some(chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string());
    let iso = local.unwrap_or_else(|| crate::session::timestamp(crate::session::millis()));
    let part = |range: std::ops::Range<usize>| {
        iso.get(range)
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0)
    };
    (
        (part(11..13) << 11) | (part(14..16) << 5) | (part(17..19) >> 1),
        ((part(0..4).clamp(1980, 2107) - 1980) << 9) | (part(5..7) << 5) | part(8..10),
    )
}

#[derive(Default)]
struct Sizes {
    crc: u32,
    compressed: u32,
    original: u32,
}

fn compress(input: File, output: &mut File) -> Result<Sizes, Error> {
    let mut input = BufReader::new(input);
    let mut compressor = CompressorOxide::new(create_comp_flags_from_zip_params(6, 0, 0));
    let mut buffer = [0; 16384];
    let mut sizes = Sizes {
        crc: u32::MAX,
        ..Default::default()
    };
    loop {
        let data = input.fill_buf()?;
        let flush = if data.is_empty() {
            MZFlush::Finish
        } else {
            MZFlush::None
        };
        let result = deflate(&mut compressor, data, &mut buffer, flush);
        let status = result
            .status
            .map_err(|e| format!("ZIP compression failed: {e:?}"))?;
        for byte in &data[..result.bytes_consumed] {
            sizes.crc =
                (sizes.crc >> 8) ^ CRC_TABLE[((sizes.crc ^ u32::from(*byte)) & 0xff) as usize];
        }
        sizes.original = sizes
            .original
            .checked_add(u32::try_from(result.bytes_consumed)?)
            .ok_or("ZIP entry exceeds 4 GiB")?;
        sizes.compressed = sizes
            .compressed
            .checked_add(u32::try_from(result.bytes_written)?)
            .ok_or("Compressed ZIP entry exceeds 4 GiB")?;
        output.write_all(&buffer[..result.bytes_written])?;
        input.consume(result.bytes_consumed);
        if status == MZStatus::StreamEnd {
            break;
        }
    }
    sizes.crc = !sizes.crc;
    Ok(sizes)
}

fn contents(output: &mut File, files: &[(String, PathBuf)]) -> Result<(), Error> {
    let count = u16::try_from(files.len()).map_err(|_| "Too many files for a classic ZIP")?;
    let (time, date) = timestamp();
    let mut directory = Vec::new();
    for (name, path) in files {
        let len = u16::try_from(name.len()).map_err(|_| "ZIP entry name is too long")?;
        let input = File::open(path)?;
        let offset = u32::try_from(output.stream_position()?).map_err(|_| "ZIP exceeds 4 GiB")?;
        let mut local = [0u8; 30];
        local[..4].copy_from_slice(&0x04034b50u32.to_le_bytes());
        local[4..6].copy_from_slice(&20u16.to_le_bytes());
        local[6..8].copy_from_slice(&0x0800u16.to_le_bytes());
        local[8..10].copy_from_slice(&8u16.to_le_bytes());
        local[10..12].copy_from_slice(&time.to_le_bytes());
        local[12..14].copy_from_slice(&date.to_le_bytes());
        local[26..28].copy_from_slice(&len.to_le_bytes());
        output.write_all(&local)?;
        output.write_all(name.as_bytes())?;
        let sizes = compress(input, output)?;
        let end = output.stream_position()?;
        local[14..18].copy_from_slice(&sizes.crc.to_le_bytes());
        local[18..22].copy_from_slice(&sizes.compressed.to_le_bytes());
        local[22..26].copy_from_slice(&sizes.original.to_le_bytes());
        output.seek(SeekFrom::Start(u64::from(offset) + 14))?;
        output.write_all(&local[14..26])?;
        output.seek(SeekFrom::Start(end))?;
        let mut central = [0u8; 46];
        central[..4].copy_from_slice(&0x02014b50u32.to_le_bytes());
        central[4..6].copy_from_slice(&20u16.to_le_bytes());
        central[6..32].copy_from_slice(&local[4..30]);
        central[42..46].copy_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(&central);
        directory.extend_from_slice(name.as_bytes());
    }
    let offset = u32::try_from(output.stream_position()?).map_err(|_| "ZIP exceeds 4 GiB")?;
    let size = u32::try_from(directory.len()).map_err(|_| "ZIP directory exceeds 4 GiB")?;
    output.write_all(&directory)?;
    let mut end = [0u8; 22];
    end[..4].copy_from_slice(&0x06054b50u32.to_le_bytes());
    end[8..10].copy_from_slice(&count.to_le_bytes());
    end[10..12].copy_from_slice(&count.to_le_bytes());
    end[12..16].copy_from_slice(&size.to_le_bytes());
    end[16..20].copy_from_slice(&offset.to_le_bytes());
    output.write_all(&end)?;
    Ok(())
}

pub(super) fn write(output: &Path, files: &[(String, PathBuf)]) -> Result<(), Error> {
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| e.to_string())?;
    let temp = output.with_file_name(format!(
        ".pi-bug-report-{:032x}.tmp",
        u128::from_be_bytes(nonce)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    let result = (|| {
        contents(&mut file, files)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, output)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_reader_checks_crc_sizes_names_and_atomic_failure() {
        let mut nonce = [0u8; 8];
        getrandom::getrandom(&mut nonce).unwrap();
        let dir = std::env::temp_dir().join(format!("pi-zip-{}", u64::from_ne_bytes(nonce)));
        fs::create_dir(&dir).unwrap();
        let report = dir.join("report.zip");
        let source = dir.join("sample");
        let empty = dir.join("empty");
        let mut data = Vec::new();
        for value in 0..70000u32 {
            data.extend_from_slice(&value.to_le_bytes());
        }
        fs::write(&source, data).unwrap();
        fs::write(&empty, []).unwrap();
        write(
            &report,
            &[
                ("logs/会話.jsonl".into(), source.clone()),
                ("empty".into(), empty),
            ],
        )
        .unwrap();
        let check = std::process::Command::new(if cfg!(windows) { "python" } else { "python3" })
            .args([
                "-c",
                r#"
import sys, zipfile
from datetime import datetime
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.namelist() == ['logs/会話.jsonl', 'empty']
    assert z.testzip() is None and z.read('empty') == b''
    assert z.read('logs/会話.jsonl') == open(sys.argv[2], 'rb').read()
    for info in z.infolist():
        assert info.compress_type == zipfile.ZIP_DEFLATED and info.flag_bits == 0x800
        assert info.create_system == 0 and info.extract_version == 20
        if sys.platform == 'win32':
            assert abs((datetime.now() - datetime(*info.date_time)).total_seconds()) < 120
    assert z.infolist()[0].compress_size < z.infolist()[0].file_size
"#,
            ])
            .arg(&report)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            check.status.success(),
            "{}",
            String::from_utf8_lossy(&check.stderr)
        );
        let original = fs::read(&report).unwrap();
        assert!(
            write(
                &report,
                &[
                    ("sample".into(), source),
                    ("missing".into(), dir.join("absent"))
                ]
            )
            .is_err()
        );
        assert_eq!(fs::read(&report).unwrap(), original);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        fs::remove_dir_all(dir).unwrap();
    }
}
