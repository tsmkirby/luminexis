use lx_history::{History, read_xmp, write_export_xmp};
use lx_pipe::{
    raw_input::open,
    raw_prefix::{StockCache, render_stock_cached_shared},
};
use sha2::{Digest, Sha256};
use std::{env, path::Path, sync::Barrier, thread};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [xt5, d750] = args.as_slice() else {
        return Err("expected X-T5 and D750 RAW snapshots".into());
    };
    let threads = lx_par::threads();
    let xt5 = open(Path::new(xt5), threads)?;
    let d750 = open(Path::new(d750), threads)?;
    let mut original = xt5.history(Default::default())?;
    let nikon = d750.history(Default::default())?;
    let fit = Some([1169, 782]);
    let loupe = [512, 512, 384, 384];
    let mut cache = StockCache::default();

    let hash = |samples: &[f32]| -> String {
        format!("{:x}", Sha256::digest(bytemuck::cast_slice(samples)))
    };
    let mut last = None;
    let mut captures = Vec::new();
    let mut check_edit = |history: &History, label: &str| -> Result<(), String> {
        let expected = hash(
            &StockCache::default()
                .render_window(&xt5, history, loupe)?
                .data,
        );
        let retained = hash(&cache.render_window(&xt5, history, loupe)?.data);
        assert_eq!(expected, retained, "before Fit: {label}");
        render_stock_cached_shared(&mut cache, &xt5, history, fit)?;
        let retained = hash(&cache.render_window(&xt5, history, loupe)?.data);
        assert_eq!(expected, retained, "after Fit: {label}");
        assert_ne!(last.as_ref(), Some(&expected), "{label} was inactive");
        last = Some(expected.clone());
        captures.push(expected);
        Ok(())
    };
    let red = original.get_param("temperature", "red")?;
    let clip = original.get_param("highlights", "clip")?;
    for (module, field, value) in [
        ("highlights", "clip", clip),
        ("highlights", "clip", 0.05),
        ("temperature", "red", red * 1.2),
    ] {
        original.set_param(module, field, value)?;
        check_edit(&original, &format!("{module}.{field}"))?;
    }
    // The editor's numeric fields don't include the RAW prepare white point.
    // Replay the actual v2 history bytes used by the import path.
    let mut imported = read_xmp(&write_export_xmp(&original))?;
    let raw = imported
        .rows
        .iter_mut()
        .rev()
        .find(|row| row.instance.operation == "rawprepare" && row.enabled)
        .ok_or("missing rawprepare history")?;
    if raw.version != 2 || raw.params.len() != 32 {
        return Err("unexpected rawprepare parameter version".into());
    }
    let white = u16::from_le_bytes(raw.params[24..26].try_into()?);
    let edited = ((u32::from(white) * 4 / 5) as u16).to_le_bytes();
    raw.params[24..26].copy_from_slice(&edited);
    original = History::load_import(xt5.metadata.clone(), Default::default(), imported)?;
    check_edit(&original, "rawprepare white point")?;
    let expected = hash(
        &StockCache::default()
            .render_window(&d750, &nikon, loupe)?
            .data,
    );
    assert_eq!(
        expected,
        hash(&cache.render_window(&d750, &nikon, loupe)?.data)
    );
    let mut nikon_only = StockCache::default();
    render_stock_cached_shared(&mut nikon_only, &d750, &nikon, fit)?;
    let expected = hash(&nikon_only.render_window(&d750, &nikon, loupe)?.data);
    render_stock_cached_shared(&mut cache, &d750, &nikon, fit)?;
    assert_eq!(
        expected,
        hash(&cache.render_window(&d750, &nikon, loupe)?.data)
    );
    captures.push(expected);
    assert_eq!(
        last.unwrap(),
        hash(&cache.render_window(&xt5, &original, loupe)?.data)
    );
    render_stock_cached_shared(&mut cache, &xt5, &original, fit)?;

    let second = [1152, 960, 512, 256];
    let expected =
        [loupe, second].map(|rect| hash(&cache.render_window(&xt5, &original, rect).unwrap().data));
    let rendezvous = Barrier::new(2);
    let concurrent = thread::scope(|scope| {
        [loupe, second]
            .map(|rect| {
                let rendezvous = &rendezvous;
                let cache = &cache;
                let photo = &xt5;
                let history = &original;
                scope.spawn(move || {
                    rendezvous.wait();
                    hash(&cache.render_window(photo, history, rect).unwrap().data)
                })
            })
            .map(|worker| worker.join().unwrap())
    });
    assert_eq!(concurrent, expected, "concurrent window output differs");
    captures.extend(expected);
    println!("P859_CACHE_CHECK\t{threads}\t{}", captures.join(","));
    Ok(())
}
