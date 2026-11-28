use engine_assets::{
    AssetRegistry, AssetRoot, DdsTexture,
    cook_cache::{self, COOK_VERSION, CookLimits, CookSnapshot},
};
use std::{error::Error, path::PathBuf};

pub fn run(mut args: impl Iterator<Item = String>) -> Result<(), Box<dyn Error>> {
    let mut root = None;
    let mut cache = None;
    let mut source = None;
    let mut json = false;
    let mut export = None;
    let mut force = false;
    let mut limits = crate::cache::CacheFlags::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" if root.is_none() => {
                root = Some(PathBuf::from(
                    args.next().ok_or("--root needs a directory")?,
                ))
            }
            "--cache" if cache.is_none() => {
                cache = Some(PathBuf::from(
                    args.next().ok_or("--cache needs a directory")?,
                ))
            }
            "--json" if !json => json = true,
            "--output" if export.is_none() => {
                export = Some(PathBuf::from(args.next().ok_or("--output needs a file")?))
            }
            "--force" if !force => force = true,
            _ if limits.consume(&arg, &mut args)? => {}
            _ if arg.starts_with('-') => {
                return Err(format!("unknown/duplicate option {arg}").into());
            }
            _ if source.is_none() => source = Some(arg),
            _ => return Err("cook accepts one source asset".into()),
        }
    }
    limits.policy.validate()?;
    let root = AssetRoot::discover(root.as_deref())?;
    let registry = AssetRegistry::scan(&root)?;
    let source = source.ok_or("cook --root DIR [--cache DIR] [--json] INPUT")?;
    let lower = source.to_ascii_lowercase();
    let model = lower.ends_with(".glb") || lower.ends_with(".gltf");
    let material = lower.ends_with(".material.json");
    let audio = lower.ends_with(".wav") || lower.ends_with(".ogg");
    if force && export.is_none() {
        return Err("--force requires --output".into());
    }
    if export.as_ref().is_some_and(|p| {
        !p.extension().is_some_and(|e| {
            e.eq_ignore_ascii_case(if model {
                "ubem"
            } else if material {
                "ubemat"
            } else if audio {
                "ogg"
            } else {
                "dds"
            })
        })
    }) {
        return Err(
            "model/material/audio/image output requires .ubem/.ubemat/.ogg/.dds respectively"
                .into(),
        );
    }
    if ![".png", ".jpg", ".jpeg", ".dds"]
        .iter()
        .any(|ext| lower.ends_with(ext))
        && !model
        && !material
        && !audio
    {
        return Err(
            "cook supports static GLB/glTF, material documents, WAV/Ogg and PNG/JPEG/DDS".into(),
        );
    }
    let source = root.virtual_path(&source)?.as_str().to_owned();
    let meta = registry
        .metadata(&source)?
        .ok_or("source needs metadata; run new-meta")?;
    let options = meta
        .settings
        .get("cook")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let cache = cache.unwrap_or_else(|| PathBuf::from("target/asset-cache"));
    let worker = std::thread::Builder::new()
        .name("ube-asset-cook".into())
        .spawn(move || {
            if audio {
                let config:engine_audio::cook::AudioCookOptions=serde_json::from_value(options.clone()).map_err(|e|format!("audio settings.cook: {e}"))?;
                config.validate()?;
                let snapshot=CookSnapshot::capture(&root,&registry,&source,options,
                    engine_audio::cook::AUDIO_COOK_VERSION,CookLimits {file_bytes:engine_audio::MAX_AUDIO_INPUT,input_bytes:engine_audio::MAX_AUDIO_INPUT+64*1024,output_bytes:engine_audio::MAX_AUDIO_INPUT,..CookLimits::default()})?;
                let mut producer_ran=false;
                let output=cook_cache::get_or_build_with_policy(&cache,&snapshot,&limits.policy,|s| {
                    producer_ran=true;engine_audio::cook::cook_audio(s.source_bytes(),config,256*1024*1024,engine_audio::MAX_AUDIO_INPUT)
                })?;
                let decoded=engine_audio::AudioClip::decode_bytes_limited(&output.bytes,"cached-audio",256*1024*1024).map_err(|e|e.to_string())?;
                if !output.bytes.starts_with(b"OggS") {return Err("cached audio is not Ogg".into());}
                if let Some(path)=&export {crate::texture_cook::publish(path,&output.bytes,force).map_err(|e|e.to_string())?;}
                return Ok::<_,String>(serde_json::json!({"operation":"cook","source":source,"key":snapshot.key(),
                    "cache_status":output.status,"cache_object":output.path,"cache_maintenance":output.maintenance,"inputs":snapshot.recipe().inputs,
                    "format":"ogg-vorbis","channels":decoded.channels(),"sample_rate":decoded.sample_rate(),"frames":decoded.frames(),
                    "decoded_bytes":decoded.retained_bytes(),"cooked_bytes":output.bytes.len(),"producer_ran":producer_ran,"worker_cook_pipeline":true}));
            }
            if material {
                if !options.as_object().is_some_and(|o|o.is_empty()) {return Err("unsupported material settings.cook; expected an empty object".into());}
                let snapshot=CookSnapshot::capture(&root,&registry,&source,options,
                    engine_assets::material_codec::MATERIAL_COOK_VERSION,CookLimits::default())?;
                let mut producer_ran=false;
                let output=cook_cache::get_or_build_with_policy(&cache,&snapshot,&limits.policy,|s| {
                    producer_ran=true;engine_assets::material_codec::cook_material(s,CookLimits::default().output_bytes)
                })?;
                let data=engine_assets::material_codec::decode_material(&output.bytes,CookLimits::default().output_bytes)?;
                if let Some(path)=&export {crate::texture_cook::publish(path,&output.bytes,force).map_err(|e|e.to_string())?;}
                let mut images=std::collections::HashSet::new();
                let stored=data.textures().filter(|t|images.insert(std::sync::Arc::as_ptr(&t.image))).map(|t|t.image.stored_pixel_and_block_bytes()).sum::<usize>();
                return Ok::<_,String>(serde_json::json!({"operation":"cook","source":source,"key":snapshot.key(),
                    "cache_status":output.status,"cache_object":output.path,"cache_maintenance":output.maintenance,"inputs":snapshot.recipe().inputs,
                    "format":"ubemat-v1","images":images.len(),"stored_image_bytes":stored,"required_uv_sets":data.required_uv_sets(),
                    "cooked_bytes":output.bytes.len(),"producer_ran":producer_ran,"worker_cook_pipeline":true}));
            }
            if model {
                let (config, _) = engine_assets::model_codec::parse_cook_settings(&options)?;
                let snapshot=CookSnapshot::capture_selected_model(&root,&registry,&source,options,
                    engine_assets::model_codec::MODEL_COOK_VERSION,CookLimits::default())?;
                let mut producer_ran=false;
                let output=cook_cache::get_or_build_with_policy(&cache,&snapshot,&limits.policy,|s| {
                    producer_ran=true;engine_assets::model_codec::cook_model(s,config,CookLimits::default().output_bytes)
                })?;
                let cooked=engine_assets::model_codec::decode_model(&output.bytes,CookLimits::default().output_bytes)?;
                if let Some(path)=&export {crate::texture_cook::publish(path,&output.bytes,force).map_err(|e|e.to_string())?;}
                return Ok::<_,String>(serde_json::json!({"operation":"cook","source":source,"key":snapshot.key(),
                    "cache_status":output.status,"cache_object":output.path,"cache_maintenance":output.maintenance,"inputs":snapshot.recipe().inputs,
                    "format":format!("ubemodel-v{}", output.bytes[8]),"animation":cooked.animation.as_ref().map(|a|serde_json::json!({"skins":a.skin_count(),"clips":a.clips().len(),"sample_rate":a.sample_rate})),"vertex_stride":size_of::<engine_assets::ModelVertex>(),"tangent_frames_uv0":cooked.model.meshes.iter().flat_map(|m|&m.vertices).filter(|v|v.tangent[3]!=0.).count(),"tangent_frames_uv1":cooked.model.meshes.iter().flat_map(|m|&m.vertices).filter(|v|v.tangent_1[3]!=0.).count(),"collision_primitives":cooked.model.collision.len(),"collision_trimeshes":cooked.model.collision.iter().filter(|c|c.triangle_mesh().is_some()).count(),"collision_hulls":cooked.model.collision.iter().filter(|c|c.convex_hull().is_some()).count(),"collision_status":cooked.model.collision.iter().map(|c|serde_json::json!({"triangle":c.triangle_status(),"hull":c.hull_status()})).collect::<Vec<_>>(),"mode":cooked.options.mode,"optimized":cooked.options.optimize,
                    "primitives":cooked.model.meshes.len(),"nodes":cooked.model.graph.nodes().len(),
                    "instances":cooked.model.graph.instances().len(),"bounds":cooked.bounds,"world_bounds":cooked.world_bounds,
                    "optimization":cooked.stats,"cooked_bytes":output.bytes.len(),"producer_ran":producer_ran,
                    "worker_cook_pipeline":true}));
            }
            let snapshot = CookSnapshot::capture(
                &root,
                &registry,
                &source,
                options.clone(),
                COOK_VERSION,
                CookLimits::default(),
            )?;
            let options=engine_assets::cook_cache::TextureCookOptions::for_source(options,
                snapshot.source_bytes(),CookLimits::default().output_bytes)?;
        let mut producer_ran = false;
        let output = cook_cache::get_or_build_with_policy(&cache, &snapshot, &limits.policy, |snapshot| {
            producer_ran = true;
                cook_cache::cook_texture(snapshot, options)
            })?;
            let dds = DdsTexture::parse(&output.bytes, CookLimits::default().output_bytes)?;
            if dds.format != options.format || dds.color_space != options.color_space {
                return Err("cached texture format/space conflicts with recipe".to_string());
            }
            if let Some(path)=&export {crate::texture_cook::publish(path,&output.bytes,force).map_err(|e|e.to_string())?;}
            Ok::<_, String>(serde_json::json!({"operation":"cook","source":source,
            "key":snapshot.key(),"cache_status":output.status,"cache_object":output.path,"cache_maintenance":output.maintenance,
            "inputs":snapshot.recipe().inputs,"format":dds.format,"color_space":dds.color_space,
            "width":dds.width,"height":dds.height,"mip_levels":dds.levels.len(),
            "cooked_bytes":output.bytes.len(),"worker_cook_pipeline":true,"producer_ran":producer_ran}))
        })?;
    let report = worker.join().map_err(|_| "asset cook worker failed")??;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "{}: {} ({} bytes), cache {}",
            report["source"].as_str().unwrap_or_default(),
            report["format"].as_str().unwrap_or_default(),
            report["cooked_bytes"],
            report["cache_status"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}
