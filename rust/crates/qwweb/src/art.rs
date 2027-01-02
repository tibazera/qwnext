use super::*;
use qwcore::fs::{ART_FOLDER, ART_PACKS, ArtPack};

#[derive(Default, Debug, PartialEq)]
pub struct ArtStatus {
    pub some: bool,
    pub missing: u64,
    pub received: u64,
}

pub fn art_status(own: &Path) -> io::Result<ArtStatus> {
    let mut status = ArtStatus::default();
    for pack in ART_PACKS {
        let target = path(own, &format!("{ART_FOLDER}/{}", pack.name))?;
        if metadata(&target)?.is_some_and(|m| m.len() == pack.size) {
            status.some = true;
            continue;
        }
        status.missing += pack.size;
        let zip = path(own, &format!("{ART_FOLDER}.download/{}", pack.name))?;
        let m = metadata(&zip)?.or(metadata(&zip.with_added_extension("part"))?);
        status.received += m.map_or(0, |m| m.len().min(pack.size));
    }
    Ok(status)
}

impl Web {
    pub fn art(
        &self,
        base: &str,
        own: &Path,
        check: bool,
        control: impl FnMut(&ArtPack, u64) -> Action,
    ) -> io::Result<()> {
        self.packs(base, own, check, &ART_PACKS, control)
    }

    pub(crate) fn packs(
        &self,
        base: &str,
        own: &Path,
        check: bool,
        packs: &[ArtPack],
        mut control: impl FnMut(&ArtPack, u64) -> Action,
    ) -> io::Result<()> {
        let mut ready = Vec::new();
        for pack in packs {
            let target = path(own, &format!("{ART_FOLDER}/{}", pack.name))?;
            if metadata(&target)?.is_some_and(|m| m.len() == pack.size)
                && (!check || digest(&target, || control(pack, 0).check(None))? == pack.sha256)
            {
                continue;
            }
            let zip = path(own, &format!("{ART_FOLDER}.download/{}", pack.name))?;
            if !metadata(&zip)?.is_some_and(|m| m.len() == pack.size)
                || digest(&zip, || control(pack, pack.size).check(None))? != pack.sha256
            {
                self.fetch(
                    &format!("{base}{}", pack.name),
                    &zip,
                    pack.size,
                    pack.sha256,
                    true,
                    |n| control(pack, n),
                )?;
            }
            ready.push((zip, target));
        }
        for (zip, target) in ready {
            fs::rename(zip, target)?;
        }
        Ok(())
    }
}
