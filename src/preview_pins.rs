use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path};
pub const ROOT: &str = "/home/bstar/projects/star/starflux";
pub(crate) fn pins(root: &Path) -> Result<()> {
    let manifest = fs::read(root.join("scripts/preview-source-pins.json"))?;
    // Bind the reviewed manifest itself. Changing a script and regenerating
    // its local digest must not authorize a different launcher.
    ensure!(
        format!("{:x}", Sha256::digest(&manifest))
            == "b34327e306cf33d3c71462d40e53023c314d92f47726c9d1e42a9661a6a801f5",
        "Unreviewed Preview manifest"
    );
    for (name, hash) in serde_json::from_slice::<BTreeMap<String, String>>(&manifest)? {
        let path = root.join(name);
        ensure!(
            path.canonicalize()? == path
                && format!("{:x}", Sha256::digest(fs::read(path)?)) == hash,
            "Stale Preview source"
        );
    }
    Ok(())
}

#[test]
fn packaged_preview_sources_match_reviewed_manifest() -> Result<()> {
    pins(Path::new(env!("CARGO_MANIFEST_DIR")))
}
