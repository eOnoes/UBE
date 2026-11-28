//! Offline source checks. No GPU, native window, asset publication or metadata mutation.
use crate::{
    AssetMetadata, AssetRegistry, AssetRoot, MaterialDocument, RegistryError, TextureData,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};
const LIMIT: usize = 512 * 1024 * 1024;
const MAX_REPORT: usize = 4096;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Prop,
    Building,
    Character,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryBudget {
    pub max_triangles: u64,
    pub max_texture_side: u32,
    pub max_texture_bytes: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetBudgets {
    pub version: u32,
    pub prop: CategoryBudget,
    pub building: CategoryBudget,
    pub character: CategoryBudget,
}
impl AssetBudgets {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 64 * 1024 {
            return Err("budgets.toml exceeds 64 KiB".into());
        }
        let b: Self = toml::from_str(std::str::from_utf8(bytes).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if b.version != 1 {
            return Err("unsupported budgets version; expected 1".into());
        }
        for category in [Category::Prop, Category::Building, Category::Character] {
            let v = b.category(category);
            if v.max_texture_side == 0
                || v.max_texture_side > 16384
                || v.max_texture_bytes > LIMIT as u64
            {
                return Err(format!("{category:?} budget exceeds hard texture limits"));
            }
        }
        Ok(b)
    }
    pub fn category(&self, c: Category) -> CategoryBudget {
        match c {
            Category::Prop => self.prop,
            Category::Building => self.building,
            Category::Character => self.character,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    BudgetConfig,
    Metadata,
    MissingMetadata,
    DuplicateId,
    Category,
    MissingNormals,
    MissingUv,
    PrimitiveType,
    TextureSize,
    MissingMips,
    UnappliedScale,
    DegenerateTriangles,
    TriangleBudget,
    TextureBudget,
    InvalidAsset,
    ValidationLimit,
}
#[derive(Debug, Serialize)]
pub struct ValidationIssue {
    pub path: String,
    pub rule: Rule,
    pub details: String,
}
#[derive(Debug, Default, Serialize)]
pub struct AssetMetrics {
    pub path: String,
    pub category: Option<Category>,
    pub coverage: String,
    pub unique_triangles: u64,
    pub triangles: u64,
    pub texture_rgba_bytes: u64,
    pub images: usize,
    pub max_texture_side: u32,
    pub content_decoded: bool,
}
#[derive(Debug, Serialize)]
pub struct ValidationReport {
    pub version: u32,
    pub passed: bool,
    pub content_coverage_complete: bool,
    pub truncated: bool,
    pub budgets_path: String,
    pub assets: Vec<AssetMetrics>,
    pub issues: Vec<ValidationIssue>,
}
impl ValidationReport {
    fn issue(&mut self, path: &str, rule: Rule, details: impl Into<String>) {
        self.passed = false;
        if self.issues.len() < MAX_REPORT - 1 {
            self.issues.push(ValidationIssue {
                path: clipped(path, 4096).into(),
                rule,
                details: clipped(&details.into(), 4096).into(),
            });
        } else if !self.truncated {
            self.truncated = true;
            self.issues.push(ValidationIssue {
                path: clipped(path, 4096).into(),
                rule: Rule::ValidationLimit,
                details: "validation issue limit reached; split the check".into(),
            });
        }
    }
}
fn clipped(text: &str, limit: usize) -> &str {
    let mut end = text.len().min(limit);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
fn category(meta: Option<&AssetMetadata>) -> Result<Category, String> {
    match meta.and_then(|m| m.settings.get("category")) {
        None => Ok(Category::Prop),
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("settings.category: {e}")),
    }
}
fn texture_rules(
    r: &mut ValidationReport,
    path: &str,
    w: u32,
    h: u32,
    stored: usize,
    b: CategoryBudget,
) {
    if w > b.max_texture_side || h > b.max_texture_side {
        r.issue(
            path,
            Rule::TextureSize,
            format!("{w}x{h} exceeds side limit {}", b.max_texture_side),
        );
    }
    if (!w.is_power_of_two() || !h.is_power_of_two()) && stored == 1 {
        r.issue(
            path,
            Rule::MissingMips,
            "non-power-of-two source has no stored mip chain; cook a full DDS chain",
        );
    }
}
fn rgba_bytes(w: u32, h: u32) -> u64 {
    let (mut w, mut h) = (u64::from(w), u64::from(h));
    let mut n = 0;
    loop {
        n += w * h * 4;
        if w == 1 && h == 1 {
            break;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    n
}
fn texture(
    root: &AssetRoot,
    path: &str,
    b: CategoryBudget,
    r: &mut ValidationReport,
    decode: bool,
) -> Result<AssetMetrics, String> {
    let dds = path.to_ascii_lowercase().ends_with(".dds");
    let bytes = root
        .read_limited(
            path,
            if dds {
                crate::DDS_INPUT_LIMIT
            } else {
                crate::image_decode::MAX_IMAGE_INPUT
            } as u64,
        )
        .map_err(|e| e.to_string())?;
    let (w, h, stored) = if dds || bytes.starts_with(b"DDS ") {
        let d = crate::DdsTexture::parse(&bytes, LIMIT)?;
        (d.width, d.height, d.levels.len())
    } else {
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
        (w, h, 1)
    };
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        r.issue(
            path,
            Rule::TextureSize,
            "image dimensions exceed hard 16384 side limit",
        );
        return Ok(AssetMetrics {
            path: path.into(),
            coverage: "texture".into(),
            max_texture_side: w.max(h),
            ..Default::default()
        });
    }
    texture_rules(r, path, w, h, stored, b);
    let n = rgba_bytes(w, h);
    if n > b.max_texture_bytes {
        r.issue(
            path,
            Rule::TextureBudget,
            format!("RGBA full-chain {n} bytes exceed {}", b.max_texture_bytes),
        );
    }
    let decoded =
        decode && w <= b.max_texture_side && h <= b.max_texture_side && n <= b.max_texture_bytes;
    if decoded {
        if dds || bytes.starts_with(b"DDS ") {
            crate::DdsTexture::parse(&bytes, LIMIT)?.to_rgba8(LIMIT)?;
        } else {
            crate::image_decode::rgba8(&bytes, None, LIMIT, false)?;
        }
    }
    Ok(AssetMetrics {
        path: path.into(),
        coverage: "texture".into(),
        images: 1,
        texture_rgba_bytes: n,
        max_texture_side: w.max(h),
        content_decoded: decoded,
        ..Default::default()
    })
}
fn preflight(root: &AssetRoot, path: &str, r: &mut ValidationReport) -> Result<bool, String> {
    let bytes = root
        .read_limited(path, LIMIT as u64)
        .map_err(|e| e.to_string())?;
    let gltf = gltf::Gltf::from_slice(&bytes).map_err(|e| e.to_string())?;
    let scene = gltf
        .default_scene()
        .or_else(|| gltf.scenes().next())
        .ok_or("no selected glTF scene")?;
    let mut pending = Vec::new();
    for node in scene.nodes() {
        if pending.len() >= crate::MAX_MODEL_NODES {
            return Err("glTF pending roots exceed limit".into());
        }
        pending.push(node);
    }
    let mut visited = HashSet::new();
    let mut meshes = BTreeSet::new();
    while let Some(node) = pending.pop() {
        if visited.len() >= crate::MAX_MODEL_NODES || !visited.insert(node.index()) {
            return Err("invalid/cyclic/oversized glTF hierarchy".into());
        }
        if let Some(m) = node.mesh() {
            meshes.insert(m.index());
        }
        for child in node.children() {
            if pending.len() >= crate::MAX_MODEL_NODES {
                return Err("glTF pending hierarchy exceeds limit".into());
            }
            pending.push(child);
        }
    }
    let mut valid = true;
    for mesh in gltf.meshes().filter(|m| meshes.contains(&m.index())) {
        for p in mesh.primitives() {
            let context = format!("mesh {} primitive {}", mesh.index(), p.index());
            if !crate::model_topology::is_surface(p.mode()) {
                r.issue(
                    path,
                    Rule::PrimitiveType,
                    format!("{context}: expected triangles"),
                );
                valid = false;
            }
            if p.get(&gltf::Semantic::Normals).is_none() {
                r.issue(
                    path,
                    Rule::MissingNormals,
                    format!("{context}: missing NORMAL"),
                );
                valid = false;
            }
            let m = p.material();
            let pbr = m.pbr_metallic_roughness();
            let sets = [
                pbr.base_color_texture().map(|t| t.tex_coord()),
                pbr.metallic_roughness_texture().map(|t| t.tex_coord()),
                m.emissive_texture().map(|t| t.tex_coord()),
                m.normal_texture().map(|t| t.tex_coord()),
                m.occlusion_texture().map(|t| t.tex_coord()),
            ];
            for set in sets.into_iter().flatten().collect::<BTreeSet<_>>() {
                if p.get(&gltf::Semantic::TexCoords(set)).is_none() {
                    r.issue(
                        path,
                        Rule::MissingUv,
                        format!("{context}: material requires TEXCOORD_{set}"),
                    );
                    valid = false;
                }
            }
            if r.truncated {
                return Ok(false);
            }
        }
    }
    Ok(valid)
}
fn add_images<'a>(
    m: &mut AssetMetrics,
    images: impl Iterator<Item = &'a Arc<TextureData>>,
    r: &mut ValidationReport,
    path: &str,
    b: CategoryBudget,
    source_images_checked: bool,
) {
    let mut seen = HashSet::new();
    for image in images {
        if !seen.insert(Arc::as_ptr(image)) {
            continue;
        }
        m.images += 1;
        m.texture_rgba_bytes += image.upload_bytes() as u64;
        m.max_texture_side = m.max_texture_side.max(image.width.max(image.height));
        if !source_images_checked {
            texture_rules(r, path, image.width, image.height, 1 + image.mips.len(), b);
        }
    }
    if m.texture_rgba_bytes > b.max_texture_bytes {
        r.issue(
            path,
            Rule::TextureBudget,
            format!(
                "{} unique-image RGBA mip bytes exceed {}",
                m.texture_rgba_bytes, b.max_texture_bytes
            ),
        );
    }
}
fn model(
    root: &AssetRoot,
    path: &str,
    b: CategoryBudget,
    r: &mut ValidationReport,
) -> Result<AssetMetrics, String> {
    let mut metrics = AssetMetrics {
        path: path.into(),
        coverage: "model".into(),
        ..Default::default()
    };
    let raw = !root.is_packed() && !path.to_ascii_lowercase().ends_with(".ubem");
    let model = if raw {
        if !preflight(root, path, r)? {
            return Ok(metrics);
        }
        let source = root.resolve(path).map_err(|e| e.to_string())?;
        crate::load_model_with_image_check(
            &source,
            Some(root),
            LIMIT,
            None,
            crate::ImportMode::Detect,
            |image, stored| texture_rules(r, path, image.width, image.height, stored, b),
        )
        .map_err(|e| e.to_string())?
        .geometry
    } else {
        if root.is_packed()
            && root
                .resource_kind(path)
                .map_err(|e| e.to_string())?
                .is_some_and(|kind| kind != crate::pack::PackKind::Model)
        {
            return Err("packed resource is not a model".into());
        }
        let bytes = root
            .read_view(path, LIMIT as u64)
            .map_err(|e| e.to_string())?;
        crate::model_codec::decode_model(&bytes, LIMIT)?.model
    };
    metrics.content_decoded = true;
    metrics.unique_triangles = model
        .meshes
        .iter()
        .map(|m| m.indices.len() as u64 / 3)
        .sum();
    metrics.triangles = model
        .graph
        .instances()
        .iter()
        .map(|i| model.meshes[i.primitive].indices.len() as u64 / 3)
        .sum();
    if metrics.triangles > b.max_triangles {
        r.issue(
            path,
            Rule::TriangleBudget,
            format!(
                "{} instanced triangles exceed {} ({} unique)",
                metrics.triangles, b.max_triangles, metrics.unique_triangles
            ),
        );
    }
    for (index, node) in model.graph.nodes().iter().enumerate() {
        let mat = glam::Mat4::from_cols_array_2d(&node.local);
        let cols = [
            mat.x_axis.truncate(),
            mat.y_axis.truncate(),
            mat.z_axis.truncate(),
        ];
        if cols.iter().any(|v| (v.length_squared() - 1.).abs() > 1e-4)
            || cols[0].dot(cols[1]).abs() > 1e-4
            || cols[0].dot(cols[2]).abs() > 1e-4
            || cols[1].dot(cols[2]).abs() > 1e-4
            || mat.determinant() < 0.
        {
            r.issue(path,Rule::UnappliedScale,format!("node {index} ({:?}) has scale, shear or reflection; apply/bake it deliberately",node.name.as_deref().map(|s|clipped(s,80))));
        }
        if r.truncated {
            return Ok(metrics);
        }
    }
    for mesh in &model.meshes {
        let count = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| {
                let [a, b, c] = tri.map(|i| {
                    glam::DVec3::from_array(mesh.vertices[i as usize].position.map(f64::from))
                });
                let e = b - a;
                let f = c - a;
                let size = e
                    .length_squared()
                    .max(f.length_squared())
                    .max((c - b).length_squared());
                e.cross(f).length_squared() <= size * size * 1e-12
            })
            .count();
        if count > 0 {
            r.issue(
                path,
                Rule::DegenerateTriangles,
                format!(
                    "primitive {} has {count} degenerate/near-collinear triangles",
                    clipped(&mesh.name, 80)
                ),
            );
        }
        if r.truncated {
            return Ok(metrics);
        }
    }
    add_images(
        &mut metrics,
        model
            .meshes
            .iter()
            .flat_map(|m| m.material.textures().map(|t| &t.image)),
        r,
        path,
        b,
        raw,
    );
    Ok(metrics)
}
fn material(
    root: &AssetRoot,
    registry: Arc<AssetRegistry>,
    path: &str,
    b: CategoryBudget,
    r: &mut ValidationReport,
) -> Result<AssetMetrics, String> {
    if !path.to_ascii_lowercase().ends_with(".ubemat") {
        let bytes = root
            .read_limited(path, 64 * 1024)
            .map_err(|e| e.to_string())?;
        let doc: MaterialDocument = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let mut leaves = BTreeSet::new();
        for t in [
            doc.base_color_texture,
            doc.emissive_texture,
            doc.normal_texture,
            doc.metallic_roughness_texture,
            doc.occlusion_texture,
        ]
        .into_iter()
        .flatten()
        {
            leaves.insert(
                registry
                    .resolve(t.asset.id, &t.asset.path)
                    .map_err(|e| e.to_string())?
                    .as_str()
                    .to_owned(),
            );
        }
        for leaf in leaves {
            texture(root, &leaf, b, r, false)?;
        }
    }
    let data = crate::resource_assets::material(
        crate::LoadContext::for_check(root.clone(), registry, path)?,
        &crate::shared::SharedAssets::default(),
        LIMIT,
    )?
    .value;
    let mut metrics = AssetMetrics {
        path: path.into(),
        coverage: "material".into(),
        content_decoded: true,
        ..Default::default()
    };
    add_images(
        &mut metrics,
        data.material.textures().map(|t| &t.image),
        r,
        path,
        b,
        false,
    );
    Ok(metrics)
}
pub fn check_assets(root: &AssetRoot, paths: &[String], budgets_path: &str) -> ValidationReport {
    check_assets_with_registry(root, paths, budgets_path, Default::default())
}
/// Validate declared game components as well as ordinary asset content. Scene
/// coverage includes document semantics/reference types, not unselected meshes.
pub fn check_assets_with_registry(
    root: &AssetRoot,
    paths: &[String],
    budgets_path: &str,
    components: Arc<engine_scene::ComponentRegistry>,
) -> ValidationReport {
    let mut r = ValidationReport {
        version: 1,
        passed: true,
        content_coverage_complete: true,
        truncated: false,
        budgets_path: budgets_path.into(),
        assets: Vec::new(),
        issues: Vec::new(),
    };
    let budgets = match root
        .read_limited(budgets_path, 64 * 1024)
        .map_err(|e| e.to_string())
        .and_then(|b| AssetBudgets::parse(&b))
    {
        Ok(b) => b,
        Err(e) => {
            r.issue(budgets_path, Rule::BudgetConfig, e);
            return r;
        }
    };
    let registry = match AssetRegistry::scan_legacy(root) {
        Ok(v) => Arc::new(v),
        Err(e) => {
            let rule = if matches!(e, RegistryError::Duplicate { .. }) {
                Rule::DuplicateId
            } else {
                Rule::Metadata
            };
            r.issue("<registry>", rule, e.to_string());
            return r;
        }
    };
    for p in registry.missing_metadata() {
        r.issue(
            p,
            Rule::MissingMetadata,
            "missing sidecar; run ube-asset new-meta",
        );
        if r.truncated {
            return r;
        }
    }
    let mut selected = BTreeSet::new();
    let requested: Box<dyn Iterator<Item = &str> + '_> = if paths.is_empty() {
        Box::new(
            registry
                .registered_assets()
                .map(|(p, _)| p)
                .chain(registry.missing_metadata().iter().map(String::as_str)),
        )
    } else {
        Box::new(paths.iter().map(String::as_str))
    };
    let mut path_bytes = 0usize;
    for p in requested {
        match root.virtual_path(p) {
            Ok(v) => {
                if !selected.contains(v.as_str()) {
                    path_bytes = path_bytes.saturating_add(v.as_str().len());
                    if v.as_str().len() > 4096 || path_bytes > 1024 * 1024 {
                        r.issue(
                            "<selection>",
                            Rule::ValidationLimit,
                            "selected paths exceed 4096 bytes each or 1 MiB total",
                        );
                        return r;
                    }
                }
                if !selected.contains(v.as_str()) && selected.len() >= MAX_REPORT {
                    r.issue(
                        "<selection>",
                        Rule::ValidationLimit,
                        "at most 4096 assets per check",
                    );
                    return r;
                }
                selected.insert(v.as_str().to_owned());
            }
            Err(e) => r.issue(p, Rule::InvalidAsset, e.to_string()),
        }
    }
    for path in selected {
        if r.truncated {
            break;
        }
        let meta = match registry.metadata(&path) {
            Ok(v) => v,
            Err(e) => {
                r.issue(&path, Rule::Metadata, e.to_string());
                continue;
            }
        };
        if meta.is_none() && !registry.missing_metadata().contains(&path) {
            r.issue(
                &path,
                Rule::MissingMetadata,
                "asset is not registered; create valid metadata",
            );
        }
        let c = match category(meta) {
            Ok(c) => c,
            Err(e) => {
                r.issue(&path, Rule::Category, e);
                continue;
            }
        };
        let b = budgets.category(c);
        let lower = path.to_ascii_lowercase();
        let result = if lower.ends_with(".glb")
            || lower.ends_with(".gltf")
            || lower.ends_with(".ubem")
        {
            model(root, &path, b, &mut r)
        } else if [".png", ".jpg", ".jpeg", ".dds"]
            .iter()
            .any(|s| lower.ends_with(s))
        {
            texture(root, &path, b, &mut r, true)
        } else if lower.ends_with(".material.json") || lower.ends_with(".ubemat") {
            material(root, registry.clone(), &path, b, &mut r)
        } else if lower.ends_with(".wav") || lower.ends_with(".ogg") {
            root.resolve(&path)
                .map_err(|e| e.to_string())
                .and_then(|p| {
                    engine_audio::AudioClip::load_limited(p, 256 * 1024 * 1024)
                        .map(|_| AssetMetrics {
                            path: path.clone(),
                            coverage: "audio".into(),
                            content_decoded: true,
                            ..Default::default()
                        })
                        .map_err(|e| e.to_string())
                })
        } else if meta.is_some_and(|m| m.importer == "font") {
            root.read_view(&path, 16 * 1024 * 1024)
                .map_err(|e| e.to_string())
                .and_then(|bytes| {
                    ab_glyph::FontRef::try_from_slice(&bytes).map_err(|e| e.to_string())?;
                    Ok(AssetMetrics {
                        path: path.clone(),
                        coverage: "font".into(),
                        content_decoded: true,
                        ..Default::default()
                    })
                })
        } else if meta.is_some_and(|m| m.importer == "world") {
            root.read_view(&path, 16 * 1024 * 1024)
                .map_err(|e| e.to_string())
                .and_then(|b| {
                    crate::world_catalog::validate_catalog_assets(root, &registry, &b, &components)
                })
                .map(|()| AssetMetrics {
                    path: path.clone(),
                    coverage: "world catalog".into(),
                    content_decoded: true,
                    ..Default::default()
                })
        } else if meta.is_some_and(|m| m.importer == "scene") {
            root.read_view(&path, engine_scene::MAX_SCENE_BYTES as u64)
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    crate::scene_validation::validate_scene_document(
                        root,
                        &registry,
                        &bytes,
                        &components,
                    )
                })
                .map(|_| AssetMetrics {
                    path: path.clone(),
                    coverage: "scene".into(),
                    content_decoded: true,
                    ..Default::default()
                })
        } else if meta.is_some_and(|m| m.importer == "prefab") {
            root.read_view(&path, engine_scene::MAX_PREFAB_BYTES as u64)
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    crate::prefab::prepare_prefab_bytes(
                        root,
                        &registry,
                        &path,
                        &bytes,
                        components.clone(),
                    )
                })
                .map(|_| AssetMetrics {
                    path: path.clone(),
                    coverage: "prefab".into(),
                    content_decoded: true,
                    ..Default::default()
                })
        } else if lower.ends_with(".ktx2") || meta.is_some_and(|m| m.importer == "image") {
            Err("unsupported image source format; use PNG/JPEG/DDS".into())
        } else {
            root.resolve(&path)
                .map_err(|e| e.to_string())
                .map(|_| AssetMetrics {
                    path: path.clone(),
                    coverage: "metadata_only".into(),
                    ..Default::default()
                })
        };
        match result {
            Ok(mut m) => {
                if m.coverage == "metadata_only" {
                    r.content_coverage_complete = false;
                }
                m.category = Some(c);
                r.assets.push(m);
            }
            Err(e) => r.issue(&path, Rule::InvalidAsset, e),
        }
    }
    r
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;
