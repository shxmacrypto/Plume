// Les programmes que porte l'installeur : tous les fichiers bout à bout, compressés en un seul flux (filtre x86 BCJ,
// puis LZMA2), et une table (nom, position, taille, CRC-32) écrite par build.rs. Rien n'est décompressé d'avance :
// à la première demande, le flux est lu juste jusqu'à la fin du fichier voulu, une seule fois par lancement, puis
// chaque fichier est rendu comme une tranche de ce qui a été décompressé. Du code ordinaire qui lit des données :
// pas de compresseur d'exécutable, rien qui se réécrit.
//
// Partagé par build.rs (la table, le CRC) et par l'installeur (la décompression).

use lzma_rust2::{Lzma2Reader, filter::bcj::BcjReader};
use std::io::{self, Read};

/// Un fichier du flux.
#[derive(Debug)]
pub struct Entry {
    /// Le nom du fichier installé (`plume-fex.exe`).
    pub name: &'static str,
    /// Sa place dans le flux décompressé.
    pub offset: usize,
    pub size: usize,
    /// CRC-32 (IEEE) de son contenu : un flux abîmé ne s'installe pas.
    pub crc: u32,
}

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}
static CRC_TABLE: [u32; 256] = crc_table();

/// CRC-32 (celui de zip et de PNG).
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, &b| CRC_TABLE[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8))
}

fn damaged(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("damaged installer ({what})"))
}

/// Le flux en cours de décompression.
pub struct Payload<'a> {
    files: &'a [Entry],
    dec: BcjReader<Lzma2Reader<&'a [u8]>>,
    /// Ce qui a déjà été décompressé, depuis le début du flux.
    out: Vec<u8>,
    broken: bool,
}

impl<'a> Payload<'a> {
    /// Rien n'est lu ni réservé ici : seulement à la première demande.
    pub fn new(blob: &'a [u8], dict_size: u32, files: &'a [Entry]) -> Self {
        Payload { files, dec: BcjReader::new_x86(Lzma2Reader::new(blob, dict_size, None), 0), out: Vec::new(), broken: false }
    }

    /// Le fichier `name` (sans tenir compte de la casse), décompressé et vérifié.
    pub fn get(&mut self, name: &str) -> io::Result<&[u8]> {
        let files = self.files;
        let e = files
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} is not in this installer")))?;
        let end = e.offset + e.size;
        if self.out.len() < end {
            if self.broken {
                return Err(damaged("stream"));
            }
            if self.out.capacity() == 0 {
                // la taille finale d'un coup : le tampon ne se recopie jamais en grandissant
                self.out.reserve_exact(files.iter().map(|e| e.offset + e.size).max().unwrap_or(0));
            }
            let start = self.out.len();
            self.out.resize(end, 0);
            if self.dec.read_exact(&mut self.out[start..]).is_err() {
                self.out.truncate(start);
                self.broken = true;
                return Err(damaged("stream"));
            }
        }
        let bytes = &self.out[e.offset..end];
        if crc32(bytes) != e.crc {
            return Err(damaged(e.name));
        }
        Ok(bytes)
    }

    /// Combien d'octets ont été décompressés jusqu'ici (mesures, essais).
    #[cfg(test)]
    pub fn unpacked(&self) -> usize {
        self.out.len()
    }
}
