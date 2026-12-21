use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const SAMPLE_CHUNK_SIZE: usize = 64 * 1024; // 64 KB chunk
const FULL_READ_THRESHOLD: u64 = 128 * 1024; // 128 KB threshold

/// Computes a fast head-and-tail sample hash for a file.
/// For files <= 128 KB, the entire file content is read and hashed.
/// For files > 128 KB, it reads the first 64 KB, the last 64 KB, and incorporates the file size.
/// This achieves millisecond hashing on multi-gigabyte photos/videos on NAS HDDs and PCs.
pub fn compute_fast_hash<P: AsRef<Path>>(path: P) -> io::Result<String> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    let size = metadata.len();

    let mut hasher = Sha256::new();
    hasher.update(b"MESH_FAST_HASH_V1");
    hasher.update(size.to_le_bytes());

    if size <= FULL_READ_THRESHOLD {
        let mut buffer = Vec::with_capacity(size as usize);
        file.read_to_end(&mut buffer)?;
        hasher.update(&buffer);
    } else {
        // Read head chunk
        let mut head = vec![0u8; SAMPLE_CHUNK_SIZE];
        file.read_exact(&mut head)?;
        hasher.update(&head);

        // Read tail chunk
        file.seek(SeekFrom::End(-(SAMPLE_CHUNK_SIZE as i64)))?;
        let mut tail = vec![0u8; SAMPLE_CHUNK_SIZE];
        file.read_exact(&mut tail)?;
        hasher.update(&tail);
    }

    let hash_bytes = hasher.finalize();
    Ok(hex::encode(hash_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_fast_hash_generation() {
        let temp_dir = std::env::temp_dir();
        let small_path = temp_dir.join("mesh_test_small.bin");
        let large_path = temp_dir.join("mesh_test_large.bin");

        {
            let mut f = File::create(&small_path).unwrap();
            f.write_all(b"LanMesh fast hashing test").unwrap();
        }

        {
            let mut f = File::create(&large_path).unwrap();
            let data = vec![77u8; 200 * 1024];
            f.write_all(&data).unwrap();
        }

        let hash1 = compute_fast_hash(&small_path).unwrap();
        let hash2 = compute_fast_hash(&large_path).unwrap();

        assert_eq!(hash1.len(), 64);
        assert_eq!(hash2.len(), 64);
        assert_ne!(hash1, hash2);

        let _ = std::fs::remove_file(small_path);
        let _ = std::fs::remove_file(large_path);
    }
}
