//! Sparse per-instance pose deltas over shared bind-pose hierarchy data.
use crate::{ModelGraph, ModelGraphError, ModelInstance, ModelNode, checked_model_matrix};
use engine_core::{ModelNodeSelector, ModelPose};
use glam::Mat4;
#[derive(Clone, Debug)]
struct Segment {
    start: u32,
    end: u32,
    delta: Mat4,
}
#[derive(Clone, Debug)]
pub struct ResolvedModelPose {
    layout: u64,
    segments: Vec<Segment>,
}
impl ResolvedModelPose {
    pub fn layout_id(&self) -> u64 {
        self.layout
    }
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>() + self.segments.capacity() * size_of::<Segment>()
    }
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }
    pub fn apply(&self, layout: u64, instance: &ModelInstance) -> Option<[[f32; 4]; 4]> {
        if layout != self.layout {
            return None;
        }
        Some(
            (self.delta(instance.hierarchy_order) * Mat4::from_cols_array_2d(&instance.transform))
                .to_cols_array_2d(),
        )
    }
    fn delta(&self, order: u32) -> Mat4 {
        let i = self.segments.partition_point(|s| s.start <= order);
        if i > 0 && order < self.segments[i - 1].end {
            self.segments[i - 1].delta
        } else {
            Mat4::IDENTITY
        }
    }
}
type TopologyIndex = (Vec<u32>, Vec<u32>, Vec<usize>, Vec<usize>);
pub(super) fn topology(nodes: &[ModelNode]) -> Result<TopologyIndex, ModelGraphError> {
    let mut children = vec![Vec::new(); nodes.len()];
    let mut roots = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if n.source_index > u32::MAX as usize {
            return Err(ModelGraphError("source node index exceeds u32".into()));
        }
        if let Some(p) = n.parent {
            children[p].push(i);
        } else {
            roots.push(i);
        }
    }
    let mut order = vec![0; nodes.len()];
    let mut ends = order.clone();
    let mut next = 0;
    let mut stack: Vec<_> = roots.into_iter().rev().map(|i| (i, false)).collect();
    while let Some((i, exit)) = stack.pop() {
        if exit {
            ends[i] = next;
        } else {
            order[i] = next;
            next += 1;
            stack.push((i, true));
            stack.extend(children[i].iter().rev().map(|&c| (c, false)));
        }
    }
    let mut names: Vec<_> = (0..nodes.len())
        .filter(|&i| nodes[i].name.is_some())
        .collect();
    names.sort_by(|&a, &b| nodes[a].name.cmp(&nodes[b].name).then(a.cmp(&b)));
    let mut sources: Vec<_> = (0..nodes.len()).collect();
    sources.sort_by_key(|&i| (nodes[i].source_index, i));
    Ok((order, ends, names, sources))
}
impl ModelGraph {
    pub fn node_selected(&self, selector: &ModelNodeSelector) -> Result<usize, ModelGraphError> {
        selector
            .validate()
            .map_err(|e| ModelGraphError(e.to_string()))?;
        let (indices, start) = match selector {
            ModelNodeSelector::Name(name) => (
                self.name_order.as_slice(),
                self.name_order
                    .partition_point(|&i| self.nodes()[i].name.as_ref().unwrap() < name),
            ),
            ModelNodeSelector::SourceIndex(index) => (
                self.source_order.as_slice(),
                self.source_order
                    .partition_point(|&i| self.nodes()[i].source_index < *index as usize),
            ),
        };
        let matches = |i: usize| match selector {
            ModelNodeSelector::Name(n) => self.nodes()[i].name.as_ref() == Some(n),
            ModelNodeSelector::SourceIndex(n) => self.nodes()[i].source_index == *n as usize,
        };
        let i = indices
            .get(start)
            .copied()
            .filter(|&i| matches(i))
            .ok_or_else(|| ModelGraphError(format!("unknown node {selector:?}")))?;
        if indices.get(start + 1).is_some_and(|&i| matches(i)) {
            return Err(ModelGraphError(format!(
                "ambiguous node {selector:?}; use a unique source index"
            )));
        }
        Ok(i)
    }
    pub fn resolve_pose(&self, pose: &ModelPose) -> Result<ResolvedModelPose, ModelGraphError> {
        if pose.is_empty() {
            return Ok(ResolvedModelPose {
                layout: self.layout_id(),
                segments: Vec::new(),
            });
        }
        let mut edits = pose
            .edits()
            .iter()
            .map(|e| Ok((self.node_selected(&e.node)?, e.local.columns())))
            .collect::<Result<Vec<_>, ModelGraphError>>()?;
        edits.sort_by_key(|(i, _)| self.order[*i]);
        if edits.windows(2).any(|p| p[0].0 == p[1].0) {
            return Err(ModelGraphError(
                "pose selectors refer to the same node".into(),
            ));
        }
        let mut entries: Vec<Segment> = Vec::new();
        let mut active: Vec<usize> = Vec::new();
        for (i, local) in edits {
            let start = self.order[i];
            while active.last().is_some_and(|&j| entries[j].end <= start) {
                active.pop();
            }
            let parent = self.nodes()[i]
                .parent
                .map_or(Mat4::IDENTITY, |p| self.worlds[p]);
            let ancestor = active.last().map_or(Mat4::IDENTITY, |&j| entries[j].delta);
            let world = ancestor * parent * checked_model_matrix(local)?;
            checked_model_matrix(world.to_cols_array_2d())?;
            let delta = world * self.worlds[i].inverse();
            checked_model_matrix(delta.to_cols_array_2d())?;
            entries.push(Segment {
                start,
                end: self.ends[i],
                delta,
            });
            active.push(entries.len() - 1);
        }
        let mut events: Vec<_> = entries
            .iter()
            .enumerate()
            .flat_map(|(i, s)| [(s.start, Some(i)), (s.end, None)])
            .collect();
        events.sort_by_key(|(p, _)| *p);
        active.clear();
        let mut segments = Vec::new();
        let mut cursor = 0;
        for (position, entry) in events {
            if position > cursor
                && let Some(&j) = active.last()
            {
                segments.push(Segment {
                    start: cursor,
                    end: position,
                    delta: entries[j].delta,
                });
            }
            cursor = position;
            while active.last().is_some_and(|&j| entries[j].end <= position) {
                active.pop();
            }
            if let Some(i) = entry {
                active.push(i);
            }
        }
        let resolved = ResolvedModelPose {
            layout: self.layout_id(),
            segments,
        };
        // Validate composed descendants once on change, never clone vertex/image payloads.
        for (i, world) in self.worlds.iter().enumerate() {
            checked_model_matrix((resolved.delta(self.order[i]) * *world).to_cols_array_2d())?;
        }
        Ok(resolved)
    }
    pub fn posed_node_world(&self, pose: &ResolvedModelPose, node: usize) -> Option<[[f32; 4]; 4]> {
        if pose.layout_id() != self.layout_id() {
            return None;
        }
        Some((pose.delta(*self.order.get(node)?) * *self.worlds.get(node)?).to_cols_array_2d())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModelNode;
    fn node(source: usize, name: &str, parent: Option<usize>, local: Mat4) -> ModelNode {
        ModelNode {
            source_index: source,
            name: Some(name.into()),
            parent,
            local: local.to_cols_array_2d(),
            primitives: if parent.is_some() { vec![0] } else { vec![] },
        }
    }
    #[test]
    fn sparse_nested_pose_matches_exact_worlds_for_non_depth_first_storage() {
        let graph = ModelGraph::new(
            vec![
                node(
                    10,
                    "root",
                    None,
                    Mat4::from_scale(glam::Vec3::new(2., 1., 1.)),
                ),
                node(20, "door", Some(0), Mat4::from_translation(glam::Vec3::X)),
                node(
                    30,
                    "sibling",
                    Some(0),
                    Mat4::from_translation(-glam::Vec3::X),
                ),
                node(40, "handle", Some(1), Mat4::from_translation(glam::Vec3::Y)),
            ],
            1,
        )
        .unwrap();
        let mut pose = ModelPose::new();
        pose.set_local(
            "root",
            Mat4::from_scale(glam::Vec3::new(3., 1., 1.)).to_cols_array_2d(),
        )
        .unwrap();
        pose.set_local(
            ModelNodeSelector::SourceIndex(20),
            Mat4::from_translation(glam::Vec3::X * 2.).to_cols_array_2d(),
        )
        .unwrap();
        let resolved = graph.resolve_pose(&pose).unwrap();
        assert_eq!(resolved.segment_count(), 3);
        assert_eq!(
            graph.posed_node_world(&resolved, 1).unwrap()[3],
            [6., 0., 0., 1.]
        );
        assert_eq!(
            graph.posed_node_world(&resolved, 2).unwrap()[3],
            [-3., 0., 0., 1.]
        );
        assert_eq!(
            graph.posed_node_world(&resolved, 3).unwrap()[3],
            [6., 1., 0., 1.]
        );
        assert_eq!(graph.node_world(1).unwrap()[3][0], 2.);
        for instance in graph.instances() {
            assert_eq!(
                resolved.apply(graph.layout_id(), instance).unwrap(),
                graph.posed_node_world(&resolved, instance.node).unwrap()
            );
        }
        let mut author = graph.clone();
        for edit in pose.edits() {
            let i = author.node_selected(&edit.node).unwrap();
            author.set_local(i, edit.local.columns()).unwrap();
        }
        for (a, b) in graph.instances().iter().zip(author.instances()) {
            assert_eq!(resolved.apply(graph.layout_id(), a).unwrap(), b.transform);
        }
        assert!(
            resolved
                .apply(author.layout_id(), &author.instances()[0])
                .is_none()
        );
        assert!(
            resolved.retained_bytes()
                < graph.instances().len() * size_of::<crate::ModelVertex>() * 24
        );
    }
    #[test]
    fn missing_ambiguous_and_duplicate_resolved_selectors_are_rejected() {
        let graph = ModelGraph::new(
            vec![
                node(1, "same", None, Mat4::IDENTITY),
                node(2, "same", None, Mat4::IDENTITY),
            ],
            1,
        )
        .unwrap();
        let mut pose = ModelPose::new();
        pose.set_local("same", Mat4::IDENTITY.to_cols_array_2d())
            .unwrap();
        assert!(
            graph
                .resolve_pose(&pose)
                .unwrap_err()
                .to_string()
                .contains("ambiguous")
        );
        let graph = ModelGraph::new(vec![node(1, "root", None, Mat4::IDENTITY)], 0).unwrap();
        pose = ModelPose::new();
        pose.set_local("missing", Mat4::IDENTITY.to_cols_array_2d())
            .unwrap();
        assert!(graph.resolve_pose(&pose).is_err());
        pose = ModelPose::new();
        pose.set_local("root", Mat4::IDENTITY.to_cols_array_2d())
            .unwrap();
        pose.set_local(
            ModelNodeSelector::SourceIndex(1),
            Mat4::IDENTITY.to_cols_array_2d(),
        )
        .unwrap();
        assert!(
            graph
                .resolve_pose(&pose)
                .unwrap_err()
                .to_string()
                .contains("same node")
        );
    }
}
