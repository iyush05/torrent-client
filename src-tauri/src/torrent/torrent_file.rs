use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Represents a parsed .torrent file
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TorrentMetainfo {
    pub info_hash: [u8; 20],
    pub name: String,
    pub piece_length: u64,
    pub pieces: Vec<[u8; 20]>,
    pub files: Vec<TorrentFileEntry>,
    pub total_size: u64,
    pub announce: String,
    pub announce_list: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TorrentFileEntry {
    pub path: PathBuf,
    pub length: u64,
}

type BDict<'a> = BTreeMap<Cow<'a, [u8]>, bendy::value::Value<'a>>;

/// Parse raw .torrent file bytes into our TorrentMetainfo struct
pub fn parse_torrent(data: &[u8]) -> Result<TorrentMetainfo, String> {
    let decoded: bendy::value::Value =
        bendy::decoding::FromBencode::from_bencode(data).map_err(|e| format!("Bencode parse error: {}", e))?;

    let dict = match &decoded {
        bendy::value::Value::Dict(d) => d,
        _ => return Err("Torrent file root is not a dictionary".into()),
    };

    // Extract announce URL
    let announce = extract_string(dict, b"announce").unwrap_or_default();

    // Extract announce-list
    let announce_list = extract_announce_list(dict);

    // Extract info dictionary
    let info_value = dict
        .get(&Cow::Borrowed(b"info" as &[u8]))
        .ok_or("Missing 'info' dictionary")?;

    // Compute info_hash from the EXACT raw bytes of the info dict in the file
    let info_raw = extract_info_bytes(data).ok_or("Failed to extract raw info bytes for hashing")?;
    let info_hash: [u8; 20] = Sha1::digest(info_raw).into();

    let info_dict = match info_value {
        bendy::value::Value::Dict(d) => d,
        _ => return Err("'info' is not a dictionary".into()),
    };

    let name = extract_string(info_dict, b"name").unwrap_or_else(|| "unknown".to_string());
    let piece_length = extract_integer(info_dict, b"piece length")
        .ok_or("Missing piece length")? as u64;

    // Extract pieces (concatenated SHA1 hashes)
    let pieces_bytes = extract_bytes(info_dict, b"pieces").ok_or("Missing pieces")?;
    if pieces_bytes.len() % 20 != 0 {
        return Err("Invalid pieces length".into());
    }
    let pieces: Vec<[u8; 20]> = pieces_bytes
        .chunks(20)
        .map(|chunk| {
            let mut arr = [0u8; 20];
            arr.copy_from_slice(chunk);
            arr
        })
        .collect();

    // Extract files
    let (files, total_size) = if let Some(files_list) = extract_list(info_dict, b"files") {
        // Multi-file torrent
        let mut entries = Vec::new();
        let mut total = 0u64;
        for file_value in files_list {
            if let bendy::value::Value::Dict(file_dict) = file_value {
                let length = extract_integer(file_dict, b"length").unwrap_or(0) as u64;
                let path_components = extract_path_list(file_dict);
                let path: PathBuf = path_components.iter().collect();
                entries.push(TorrentFileEntry { path, length });
                total += length;
            }
        }
        (entries, total)
    } else {
        // Single-file torrent
        let length = extract_integer(info_dict, b"length").unwrap_or(0) as u64;
        let entry = TorrentFileEntry {
            path: PathBuf::from(&name),
            length,
        };
        (vec![entry], length)
    };

    Ok(TorrentMetainfo {
        info_hash,
        name,
        piece_length,
        pieces,
        files,
        total_size,
        announce,
        announce_list,
    })
}

fn extract_string(dict: &BDict, key: &[u8]) -> Option<String> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::Bytes(b) => String::from_utf8(b.to_vec()).ok(),
        _ => None,
    })
}

fn extract_integer(dict: &BDict, key: &[u8]) -> Option<i64> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::Integer(i) => Some(*i),
        _ => None,
    })
}

fn extract_bytes(dict: &BDict, key: &[u8]) -> Option<Vec<u8>> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::Bytes(b) => Some(b.to_vec()),
        _ => None,
    })
}

fn extract_list<'a>(dict: &'a BDict<'a>, key: &'a [u8]) -> Option<&'a Vec<bendy::value::Value<'a>>> {
    dict.get(&Cow::Borrowed(key)).and_then(|v| match v {
        bendy::value::Value::List(l) => Some(l),
        _ => None,
    })
}

fn extract_path_list(file_dict: &BDict) -> Vec<String> {
    if let Some(path_list) = extract_list(file_dict, b"path") {
        path_list
            .iter()
            .filter_map(|v| match v {
                bendy::value::Value::Bytes(b) => String::from_utf8(b.to_vec()).ok(),
                _ => None,
            })
            .collect()
    } else {
        vec![]
    }
}

fn extract_announce_list(dict: &BDict) -> Vec<Vec<String>> {
    if let Some(tiers) = extract_list(dict, b"announce-list") {
        tiers
            .iter()
            .filter_map(|tier| match tier {
                bendy::value::Value::List(urls) => {
                    let tier_urls: Vec<String> = urls
                        .iter()
                        .filter_map(|u| match u {
                            bendy::value::Value::Bytes(b) => String::from_utf8(b.to_vec()).ok(),
                            _ => None,
                        })
                        .collect();
                    if tier_urls.is_empty() {
                        None
                    } else {
                        Some(tier_urls)
                    }
                }
                _ => None,
            })
            .collect()
    } else {
        vec![]
    }
}

/// Extracts the exact raw bytes of the `info` dictionary to ensure a 100% accurate info_hash.
fn extract_info_bytes(data: &[u8]) -> Option<&[u8]> {
    let mut start_idx = 0;
    for i in 0..data.len().saturating_sub(7) {
        if &data[i..i + 7] == b"4:infod" {
            start_idx = i + 6; // index of 'd'
            break;
        }
    }
    
    if start_idx == 0 {
        return None;
    }
    
    let mut i = start_idx;
    let mut depth = 0;
    
    while i < data.len() {
        match data[i] {
            b'd' | b'l' => {
                depth += 1;
                i += 1;
            }
            b'i' => {
                i += 1;
                while i < data.len() && data[i] != b'e' {
                    i += 1;
                }
                i += 1; // skip 'e'
            }
            b'e' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return Some(&data[start_idx..i]);
                }
            }
            b'0'..=b'9' => {
                let mut len = 0;
                while i < data.len() && data[i] != b':' {
                    len = len * 10 + (data[i] - b'0') as usize;
                    i += 1;
                }
                i += 1; // skip ':'
                i += len; // skip string bytes
            }
            _ => return None,
        }
    }
    None
}
