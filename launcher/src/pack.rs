// La compression des programmes de l'installeur (build.rs ; les tests de l'installeur s'en servent aussi). Tous les
// fichiers bout à bout, en un seul flux : les applications partagent beaucoup de code, un flux unique le retrouve
// d'un programme à l'autre. Filtre x86 BCJ (les adresses des appels deviennent absolues, donc répétées), puis LZMA2
// au plus fort (preset 9 « extrême », dictionnaire de 32 Mio au plus).

use crate::payload::crc32;
use lzma_rust2::{Lzma2Options, Lzma2Writer, filter::bcj::BcjWriter};
use std::io::{self, Write};

/// Le flux compressé et sa table : (nom, position, taille, CRC-32) par fichier.
pub struct Packed {
    pub blob: Vec<u8>,
    pub table: Vec<(String, usize, usize, u32)>,
    /// À redonner au décompresseur (un flux LZMA2 brut ne le porte pas).
    pub dict_size: u32,
}

/// Le plus grand dictionnaire : la fenêtre du décompresseur grandit avec ce qu'il a lu, jusqu'à cette taille, en plus
/// des fichiers décompressés. Mesuré sur la 1.4.1 (34,3 Mio de programmes) : 32 Mio coûtent 27 Ko de plus qu'un
/// dictionnaire qui couvre tout, pour 82 Mio de mémoire au plus fort d'une mise à jour au lieu de 112 ; 16 Mio
/// coûteraient 0,56 Mio de plus.
const DICT_MAX: usize = 32 << 20;

pub fn pack(files: &[(String, Vec<u8>)]) -> io::Result<Packed> {
    let total: usize = files.iter().map(|f| f.1.len()).sum();
    let dict_size = total.next_multiple_of(1 << 20).clamp(1 << 20, DICT_MAX) as u32;
    let mut opts = Lzma2Options::with_preset(9);
    // « extrême » : comme xz -9e
    opts.lzma_options.dict_size = dict_size;
    opts.lzma_options.nice_len = 273;
    opts.lzma_options.depth_limit = 512;
    let mut w = BcjWriter::new_x86(Lzma2Writer::new(Vec::with_capacity(total / 3), opts), 0);
    let mut table = Vec::with_capacity(files.len());
    let mut offset = 0;
    for (name, bytes) in files {
        w.write_all(bytes)?;
        table.push((name.clone(), offset, bytes.len(), crc32(bytes)));
        offset += bytes.len();
    }
    let blob = w.finish()?.finish()?;
    Ok(Packed { blob, table, dict_size })
}
