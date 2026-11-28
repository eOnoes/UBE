//! Bounded input and preallocation checks; not a total-process memory sandbox.
use crate::{AssetError, AssetRoot, ModelVertex, TextureData, invalid};
use std::{
    borrow::Cow,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

pub(crate) const DEFAULT_MODEL_BYTES: usize = 512 * 1024 * 1024;
pub(crate) fn selected_uris(gltf: &gltf::Gltf) -> Result<Vec<&str>, String> {
    use std::collections::HashSet;
    let scene = gltf
        .default_scene()
        .or_else(|| gltf.scenes().next())
        .ok_or("no selected model scene")?;
    let mut pending = Vec::new();
    let mut nodes = HashSet::new();
    let mut meshes = HashSet::new();
    let mut buffers = HashSet::new();
    for n in scene.nodes() {
        if pending.len() >= crate::MAX_MODEL_NODES {
            return Err("model root limit".into());
        }
        pending.push(n);
    }
    while let Some(n) = pending.pop() {
        if nodes.len() >= crate::MAX_MODEL_NODES || !nodes.insert(n.index()) {
            return Err("invalid/cyclic model graph".into());
        }
        if let Some(a) = n.skin().and_then(|s| s.inverse_bind_matrices()) {
            crate::include_accessor_buffers(a, &mut buffers);
        }
        if let Some(m) = n.mesh() {
            meshes.insert(m.index());
        }
        for c in n.children() {
            if pending.len() >= crate::MAX_MODEL_NODES {
                return Err("model child limit".into());
            }
            pending.push(c);
        }
    }
    crate::animation::include_clip_buffers(&gltf.document, &mut buffers, Some(&nodes));
    let mut images = std::collections::HashMap::new();
    let mut access = |a| crate::include_accessor_buffers(a, &mut buffers);
    for m in gltf.meshes().filter(|m| meshes.contains(&m.index())) {
        for p in m.primitives() {
            for (_, a) in p.attributes() {
                access(a);
            }
            if let Some(a) = p.indices() {
                access(a);
            }
            crate::material_import::select_images(&p.material(), gltf.images().len(), &mut images)?;
        }
    }
    for i in gltf.images().filter(|i| images.contains_key(&i.index())) {
        if let gltf::image::Source::View { view, .. } = i.source() {
            buffers.insert(view.buffer().index());
        }
    }
    let mut uris = Vec::new();
    for b in gltf.buffers().filter(|b| buffers.contains(&b.index())) {
        if let gltf::buffer::Source::Uri(uri) = b.source() {
            if uris.len() >= 4096 {
                return Err("selected model URI count exceeds limit".into());
            }
            uris.push(uri);
        }
    }
    for i in gltf.images().filter(|i| images.contains_key(&i.index())) {
        if let gltf::image::Source::Uri { uri, .. } = i.source() {
            if uris.len() >= 4096 {
                return Err("selected model URI count exceeds limit".into());
            }
            uris.push(uri);
        }
    }
    if uris.len() > 4096 {
        return Err("selected model URI count exceeds limit".into());
    }
    Ok(uris)
}

pub(crate) fn read(path: &Path, limit: usize) -> Result<Vec<u8>, AssetError> {
    let mut file = File::open(path).map_err(|e| invalid(path, e.to_string()))?;
    if file
        .metadata()
        .map_err(|e| invalid(path, e.to_string()))?
        .len()
        > limit as u64
    {
        return Err(invalid(path, format!("input exceeds {limit} bytes")));
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| invalid(path, e.to_string()))?;
    if bytes.len() > limit {
        return Err(invalid(path, format!("input exceeds {limit} bytes")));
    }
    Ok(bytes)
}

pub(crate) fn uri(
    path: &Path,
    root: Option<&AssetRoot>,
    uri: &str,
    limit: usize,
    snapshot: Option<&crate::cook_cache::CookSnapshot>,
) -> Result<Vec<u8>, AssetError> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let mut parts = rest.split(";base64,");
        let first = parts.next().unwrap_or_default();
        let payload = parts.next().unwrap_or(first);
        // Upper bound before base64 allocates. At most two padding bytes are discounted.
        let padding = payload
            .bytes()
            .rev()
            .take_while(|b| *b == b'=')
            .take(2)
            .count();
        let bound = payload
            .len()
            .checked_mul(3)
            .map(|n| n / 4)
            .and_then(|n| n.checked_sub(padding));
        if bound.is_none_or(|n| n > limit) {
            return Err(invalid(
                path,
                format!("data URI exceeds {limit} decoded input bytes"),
            ));
        }
        return base64::decode(payload).map_err(|e| invalid(path, format!("data URI: {e}")));
    }
    if let Some(s) = snapshot {
        let bytes = s
            .input_uri(
                path.to_str()
                    .ok_or_else(|| invalid(path, "non UTF-8 snapshot path"))?,
                uri,
            )
            .ok_or_else(|| invalid(path, format!("dependency not captured: {uri}")))?;
        if bytes.len() > limit {
            return Err(invalid(path, "captured dependency exceeds limit"));
        }
        return Ok(bytes.to_vec());
    }
    let dependency = if let Some(root) = root {
        root.resolve_dependency(path, uri)?
            .ok_or_else(|| invalid(path, "invalid dependency URI"))?
    } else if let Some(file) = uri
        .strip_prefix("file://")
        .or_else(|| uri.strip_prefix("file:"))
    {
        PathBuf::from(file)
    } else {
        if uri.contains(':') {
            return Err(invalid(path, "unsupported dependency URI scheme"));
        }
        let decoded = urlencoding::decode(uri)
            .map_err(|_| invalid(path, "invalid UTF-8 in dependency URI"))?;
        path.parent()
            .unwrap_or_else(|| Path::new("."))
            .join(decoded.as_ref())
    };
    read(&dependency, limit).map_err(|e| invalid(path, format!("dependency {uri}: {e}")))
}

pub(crate) fn image(
    path: &Path,
    root: Option<&AssetRoot>,
    source: gltf::image::Source<'_>,
    encoding: crate::material_import::ImageEncoding,
    buffers: &[gltf::buffer::Data],
    limit: usize,
    snapshot: Option<&crate::cook_cache::CookSnapshot>,
) -> Result<(TextureData, usize), AssetError> {
    let (bytes, mime, extension): (Cow<'_, [u8]>, _, _) = match source {
        gltf::image::Source::View { view, mime_type } => {
            let end = view
                .offset()
                .checked_add(view.length())
                .ok_or_else(|| invalid(path, "image view overflow"))?;
            let bytes = buffers[view.buffer().index()]
                .get(view.offset()..end)
                .ok_or_else(|| invalid(path, "image view exceeds buffer"))?;
            (Cow::Borrowed(bytes), Some(mime_type), None)
        }
        gltf::image::Source::Uri {
            uri: source,
            mime_type,
        } => {
            let bytes = uri(
                path,
                root,
                source,
                limit.min(crate::image_decode::MAX_IMAGE_INPUT),
                snapshot,
            )?;
            let media = source
                .strip_prefix("data:")
                .and_then(|s| s.split_once(";base64,"))
                .map(|(m, _)| m);
            (
                Cow::Owned(bytes),
                mime_type.or(media),
                source.rsplit('.').next(),
            )
        }
    };
    if encoding == crate::material_import::ImageEncoding::Dds {
        let dds = crate::DdsTexture::parse(&bytes, limit).map_err(|e| invalid(path, e))?;
        let stored_levels = dds.levels.len();
        let image = dds.to_rgba8(limit).map_err(|e| invalid(path, e))?;
        return Ok((image, stored_levels));
    }
    let hint = match mime {
        Some("image/png") => Some(image::ImageFormat::Png),
        Some("image/jpeg") => Some(image::ImageFormat::Jpeg),
        None if extension == Some("png") => Some(image::ImageFormat::Png),
        None if matches!(extension, Some("jpg" | "jpeg")) => Some(image::ImageFormat::Jpeg),
        _ => None,
    };
    crate::image_decode::rgba8(&bytes, hint, limit, true)
        .map(|image| (image, 1))
        .map_err(|e| invalid(path, format!("selected scene image: {e}")))
}

pub(crate) fn charge(
    path: &Path,
    remaining: &mut usize,
    bytes: usize,
    label: &str,
) -> Result<(), AssetError> {
    *remaining = remaining.checked_sub(bytes).ok_or_else(|| {
        invalid(
            path,
            format!("{label} exceeds remaining model decode limit ({remaining} bytes)"),
        )
    })?;
    Ok(())
}

pub(crate) fn geometry(
    path: &Path,
    primitive: &gltf::Primitive<'_>,
    remaining: &mut usize,
) -> Result<(), AssetError> {
    let count = primitive
        .get(&gltf::Semantic::Positions)
        .ok_or_else(|| invalid(path, "primitive has no POSITION attribute"))?
        .count();
    if let Some(color) = primitive.get(&gltf::Semantic::Colors(0)) {
        use gltf::accessor::{DataType, Dimensions};
        let encoding = match color.data_type() {
            DataType::F32 => !color.normalized(),
            DataType::U8 | DataType::U16 => color.normalized(),
            _ => false,
        };
        if !encoding || !matches!(color.dimensions(), Dimensions::Vec3 | Dimensions::Vec4) {
            return Err(invalid(
                path,
                "COLOR_0 requires RGB or RGBA float or normalized unsigned byte/short",
            ));
        }
    }
    if count == 0 {
        return Err(invalid(path, "primitive has no vertices"));
    }
    let inputs = primitive.indices().map_or(count, |a| a.count());
    let indices = crate::model_topology::corner_count(path, primitive.mode(), inputs)?;
    for semantic in [
        gltf::Semantic::Normals,
        gltf::Semantic::Tangents,
        gltf::Semantic::Colors(0),
        gltf::Semantic::TexCoords(0),
        gltf::Semantic::TexCoords(1),
    ] {
        if let Some(a) = primitive.get(&semantic)
            && a.count() != count
        {
            return Err(invalid(path, "primitive attribute counts differ"));
        }
    }
    let vertex_storage = if crate::model_topology::splits_flat_vertices(primitive) {
        count
            .checked_add(indices)
            .ok_or_else(|| invalid(path, "flat-normal vertex count overflow"))?
    } else {
        count
    };
    let bytes = vertex_storage
        .checked_mul(size_of::<ModelVertex>())
        .and_then(|n| indices.checked_mul(4).and_then(|i| n.checked_add(i)))
        .ok_or_else(|| invalid(path, "geometry size overflow"))?;
    charge(path, remaining, bytes, "selected geometry")
}

/// Protect glTF reader's unchecked offset + stride * (count - 1) arithmetic.
pub(crate) fn accessor(path: &Path, a: gltf::Accessor<'_>) -> Result<(), AssetError> {
    fn range(
        path: &Path,
        view: gltf::buffer::View<'_>,
        offset: usize,
        count: usize,
        width: usize,
    ) -> Result<(), AssetError> {
        let stride = view.stride().unwrap_or(width);
        let end = count
            .checked_sub(1)
            .and_then(|n| n.checked_mul(stride))
            .and_then(|n| offset.checked_add(n))
            .and_then(|n| n.checked_add(width));
        if stride < width || end.is_none_or(|n| n > view.length()) {
            return Err(invalid(
                path,
                "accessor byte range exceeds view or overflows",
            ));
        }
        Ok(())
    }
    if let Some(view) = a.view() {
        range(path, view, a.offset(), a.count(), a.size())?;
    }
    if let Some(s) = a.sparse() {
        if s.count() > a.count() {
            return Err(invalid(path, "sparse count exceeds accessor count"));
        }
        range(
            path,
            s.indices().view(),
            s.indices().offset(),
            s.count(),
            s.indices().index_type().size(),
        )?;
        range(
            path,
            s.values().view(),
            s.values().offset(),
            s.count(),
            a.size(),
        )?;
    }
    Ok(())
}

pub(crate) fn sparse_indices(
    path: &Path,
    a: gltf::Accessor<'_>,
    buffers: &[gltf::buffer::Data],
) -> Result<(), AssetError> {
    let Some(sparse) = a.sparse() else {
        return Ok(());
    };
    let indices = sparse.indices();
    let view = indices.view();
    let size = indices.index_type().size();
    let stride = view.stride().unwrap_or(size);
    let start = view
        .offset()
        .checked_add(indices.offset())
        .ok_or_else(|| invalid(path, "sparse index offset overflow"))?;
    let mut previous = None;
    for n in 0..sparse.count() {
        let offset = n
            .checked_mul(stride)
            .and_then(|n| start.checked_add(n))
            .ok_or_else(|| invalid(path, "sparse index offset overflow"))?;
        let end = offset
            .checked_add(size)
            .ok_or_else(|| invalid(path, "sparse index range overflow"))?;
        let bytes = buffers[view.buffer().index()]
            .get(offset..end)
            .ok_or_else(|| invalid(path, "sparse index range exceeds buffer"))?;
        let value = match size {
            1 => bytes[0] as usize,
            2 => u16::from_le_bytes(bytes.try_into().unwrap()) as usize,
            4 => u32::from_le_bytes(bytes.try_into().unwrap()) as usize,
            _ => return Err(invalid(path, "unsupported sparse index width")),
        };
        if value >= a.count() || previous.is_some_and(|p| value <= p) {
            return Err(invalid(
                path,
                "sparse indices must be strictly increasing and within accessor count",
            ));
        }
        previous = Some(value);
    }
    Ok(())
}
