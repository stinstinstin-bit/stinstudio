//! The noise remover's model ships in the app: the files are the published ones, and they are used from there.

use sha2::{Digest, Sha256};
use wave_cleanup::dfn;

#[test]
fn the_app_carries_the_published_model_and_uses_it() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/resources/denoise");
    for f in &dfn::MODEL_FILES {
        let b = std::fs::read(dir.join(f.name)).unwrap();
        assert_eq!(b.len() as u64, f.bytes, "{}", f.name);
        let h: String = Sha256::digest(&b).iter().map(|x| format!("{x:02x}")).collect();
        assert_eq!(h, f.sha256, "{}", f.name);
    }
    dfn::use_bundled(dir.clone());
    if std::env::var_os("WAVE_CLEANUP_MODEL").is_none() {
        assert_eq!(dfn::model_dir(), dir);
    }
    assert!(dfn::installed(&dir));
    // and they are models this app can run
    dfn::DeepFilter::load(&dir, 1).unwrap();
}
