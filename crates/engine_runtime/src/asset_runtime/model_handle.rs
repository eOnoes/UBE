use super::*;
use engine_assets::{AssetKey, ResidentAsset, rig::AnimatedModel};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ModelHandle {
    Static(Handle<StaticModel>),
    Character(Handle<Arc<AnimatedModel>>),
}

impl ModelHandle {
    pub(super) fn load(
        server: &mut AssetServer,
        request: AssetRequest,
        scope: Option<&AssetScope>,
        retry: bool,
        animated: bool,
    ) -> Result<Self, String> {
        fn request_model<T: Send + Sync + 'static>(
            server: &mut AssetServer,
            request: AssetRequest,
            scope: Option<&AssetScope>,
            retry: bool,
        ) -> Result<Handle<T>, String> {
            if let Some(scope) = scope {
                server.load_scoped(scope, request)
            } else if retry {
                Ok(server.retry_failed(request))
            } else {
                Ok(server.load(request))
            }
        }
        if animated {
            request_model(server, request, scope, retry).map(Self::Character)
        } else {
            request_model(server, request, scope, retry).map(Self::Static)
        }
    }
    pub(crate) fn key(&self) -> AssetKey {
        match self {
            Self::Static(h) => h.key(),
            Self::Character(h) => h.key(),
        }
    }
    pub(crate) fn state(&self, server: &AssetServer) -> Option<AssetState> {
        match self {
            Self::Static(h) => server.state(h),
            Self::Character(h) => server.state(h),
        }
    }
    pub(crate) fn with_geometry<R>(
        &self,
        server: &AssetServer,
        visit: impl FnOnce(&StaticModel) -> R,
    ) -> Option<R> {
        match self {
            Self::Static(h) => server.with_ready(h, visit),
            Self::Character(h) => server.with_ready(h, |m| visit(m.geometry())),
        }
    }
    pub(super) fn resident(&self, server: &AssetServer) -> Option<ResidentAsset> {
        match self {
            Self::Static(h) => server.resident(h),
            Self::Character(h) => server.resident(h),
        }
    }
    pub(super) fn is_character(&self) -> bool {
        matches!(self, Self::Character(_))
    }
    pub(super) fn as_static(&self) -> Option<&Handle<StaticModel>> {
        match self {
            Self::Static(h) => Some(h),
            Self::Character(_) => None,
        }
    }
}
