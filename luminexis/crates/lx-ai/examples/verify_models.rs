use std::{collections::BTreeSet, path::PathBuf, time::Instant};

use lx_ai::{MODELS, Store, model, runtime};
use serde::Deserialize;

#[derive(Deserialize)]
struct File {
    model: String,
    file: String,
    url: String,
    bytes: u64,
    sha256: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [model_root, records_root] = args.as_slice() else {
        return Err("usage: verify_models MODEL_ROOT WRITABLE_RECORDS_ROOT".into());
    };
    let store = Store::read_only(model_root, records_root)?;
    let manifest: Vec<File> =
        serde_json::from_reader(std::fs::File::open(store.root().join("manifest.json"))?)?;
    let start = Instant::now();
    let mut models = BTreeSet::new();
    let mut files = BTreeSet::new();
    let mut bytes = 0;
    for entry in manifest {
        let spec = model(&entry.model).ok_or_else(|| format!("unknown model {}", entry.model))?;
        let file = spec
            .files
            .iter()
            .find(|file| file.name == entry.file)
            .ok_or_else(|| format!("unregistered file {}/{}", entry.model, entry.file))?;
        if (file.url, file.bytes, file.sha256) != (&entry.url, entry.bytes, &entry.sha256) {
            return Err(format!(
                "manifest differs from registry for {}/{}",
                entry.model, entry.file
            )
            .into());
        }
        if !files.insert((spec.id, file.name)) {
            return Err(format!("duplicate file {}/{}", spec.id, file.name).into());
        }
        models.insert(spec.id);
        bytes += file.bytes;
    }
    for &id in &models {
        let spec = model(id).unwrap();
        if !spec
            .files
            .iter()
            .all(|file| files.contains(&(id, file.name)))
        {
            return Err(format!("manifest is incomplete for {id}").into());
        }
        store.verify(spec)?;
    }
    println!(
        "{} models, {} files, {} bytes verified in {:.3} s",
        models.len(),
        files.len(),
        bytes,
        start.elapsed().as_secs_f64()
    );
    for spec in MODELS.iter().filter(|spec| !models.contains(spec.id)) {
        println!("Registered without manifest files: {}", spec.id);
    }
    match runtime::status() {
        Ok(path) => println!("ONNX Runtime library found at {}", path.display()),
        Err(error) => println!("ONNX Runtime unavailable: {}", error.reason()),
    }
    Ok(())
}
