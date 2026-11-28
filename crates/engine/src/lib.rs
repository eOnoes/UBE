//! Public application-facing API for the engine.
#[cfg(feature = "playtest-headless")]
pub use engine_runtime::headless_game;

#[cfg(feature = "asset-tools")]
pub use engine_runtime::asset_tools;
pub use engine_runtime::camera_obstruction;
pub use engine_runtime::diagnostics;
pub use engine_runtime::load_prefab_blueprint;
pub use engine_runtime::migration;
#[cfg(feature = "profiling")]
pub use engine_runtime::profiling;
pub use engine_runtime::{
    AssetKey, AssetPayload, AssetRequest, AssetScope, AssetScopeMonitor, AssetServer,
    AssetServerConfig, AssetState, AssetStats, AssetUploader, CacheMaintenanceReport,
    CollisionCookMode, CollisionStatus, CommitBudget, CommitReport, CookCachePolicy, Decoded,
    DevelopmentWatchConfig, DevelopmentWatchStats, Handle, LoadContext, MeshCollisionData,
    PrefabAsset, ReloadState, ResidentAsset, ServerError, TriangleGeometry, UploadAllowance,
    UploadStep, WeakHandle,
};
pub use engine_runtime::{
    BodyCommand, BodyCommandError, BodyKind, BodyMass, BodyMotion, DynamicsError,
    DynamicsStepReport, HingeMotor, JointDefinition, JointFrame, JointKind, JointStats,
    JointStatus, MAX_PHYSICS_JOINTS, RigidBody,
};
pub use engine_runtime::{CellTransition, WorldCatalog, WorldCell, WorldCellFile, WorldStreamer};
pub use engine_runtime::{
    CollisionLayerCatalog, CollisionLayerError, CollisionLayers, CollisionProfile, LayerMask,
    MAX_GAME_COLLISION_LAYERS, MAX_QUERY_EXCLUSIONS, MAX_QUERY_HITS, PhysicsQueries,
    PhysicsQueryError, PhysicsQueryFilter, QueryHit, QueryPose, QueryShape, SensorSelection,
};
pub use engine_runtime::{Component, ComponentError, QueryStats};
pub use engine_runtime::{
    ComponentApplyReport, ComponentCodec, ComponentDescriptor, ComponentField, ComponentFieldKind,
    ComponentInspection, ComponentPolicy, ComponentRecord, ComponentRegistry, ComponentValue,
    PreparedComponents,
};
pub use engine_runtime::{EntityRef, IdentityError, MAX_ORDINARY_ID, PersistentId, SceneIdentity};
pub use engine_runtime::{KeepTransform, MAX_HIERARCHY_DEPTH, RemovalStats, WorldTransformStats};
pub use engine_runtime::{
    MAX_PREFAB_BYTES, MAX_PREFAB_NESTING, MAX_PREFAB_NODES, PREFAB_FORMAT_VERSION, PrefabAddedNode,
    PrefabBlueprint, PrefabBlueprintNode, PrefabComponentEdit, PrefabComponentPatch,
    PrefabDocument, PrefabError, PrefabInstanceRecord, PrefabLibrary, PrefabMount, PrefabNode,
    PrefabNodeData, PrefabUpdateReport,
};
pub use engine_runtime::{
    MAX_SCENE_BYTES, SCENE_FORMAT_VERSION, load_scene_from_asset_root_with_registry,
    load_scene_with_prefabs, load_scene_with_registry,
};
pub use engine_runtime::{animation, rig};
pub use engine_runtime::{
    save_backend, save_control, save_format, save_fs, save_runtime, save_store, settings, user_data,
};

pub use engine_runtime::{
    AppConfig, BoxCollider, CARGO_PACKAGE_VERSION, CameraMode, CharacterConfig,
    CharacterConfigError, CharacterState, CharacterStateError, ColliderError, ENGINE_NAME,
    ENGINE_SHORT_NAME, Entity, GameFeedback, GamePlugin, HudColorRole, HudMeter, HudModel,
    HudPanel, HudSlot, HudToast, MAX_COORDINATE, MAX_SCALE, MemoryBudgets, MemoryCounter,
    ModelReference, PhysicsChanges, PlayerSnapshot, PlayerStance, RELEASE_VERSION, RuntimeError,
    Scene, SceneDataError, SceneDocument, SceneEntity, SceneError, SceneFileError,
    SceneMutationError, Transform, load_scene, run, save_scene,
};

pub use engine_runtime::BodyFrame;
pub use engine_runtime::ColliderShape;
pub use engine_runtime::DrawMemory;
pub use engine_runtime::SimulationTick;
pub use engine_runtime::input;
pub use engine_runtime::input::{
    ActionId, ActionState, ActionValue, CursorPolicy, GamepadSettings, InputBinding, InputCommand,
    InputContext, InputError, InputKey, InputMap, InputMouseButton, InputSystem, PointerSettings,
    WheelDirection,
};
pub use engine_runtime::playtest;
pub use engine_runtime::{
    ActorDefinition, ActorDrive, ActorError, ActorMotorFrame, ActorMotorState, ActorStats,
    ActorStatus, MAX_ACTORS,
};
pub use engine_runtime::{
    ActorSnapshot, NAV_ENDPOINT_ADMISSIONS, NAV_ENDPOINT_OPERATIONS, NAV_SEARCH_OPERATIONS,
    NAV_SEARCH_QUANTUM, NAV_SEPARATION_CHECKS, NavigationAgentStatus, NavigationEvent,
    NavigationProfileStatus, NavigationStats,
};
pub use engine_runtime::{AudioEmitter, SceneLight};
pub use engine_runtime::{
    CommandError, CommandOutcome, CommandTicket, GameClock, GameEvent, GameplayContext,
    MAX_GAMEPLAY_COMMANDS,
};
pub use engine_runtime::{CookedMeshKind, MeshColliderReference, MeshColliderSelection};
pub use engine_runtime::{
    DebugLine, MAX_DEBUG_LINES, NavigationDebugGeometry, NavigationDebugOptions,
    NavigationDebugStats,
};
pub use engine_runtime::{
    MAX_NAV_AGENTS, MAX_NAV_PROFILES, NavAgent, NavSettings, NavSettingsError, NavWorldDefinition,
};
pub use engine_runtime::{MAX_NAV_OBSTACLES, NavObstacle};
pub use engine_runtime::{
    MAX_PHYSICS_EVENT_PAIRS, MAX_PHYSICS_EVENTS, PhysicsEvent, PhysicsEventConfig,
    PhysicsEventError, PhysicsEventKind, PhysicsEventState, PhysicsPair,
};

pub use engine_runtime::{
    AntiAliasing, CameraCollisionConfig, CameraConfig, PresentPreference, PresentationMode,
    PresentationStatus, RenderSettings, SettingsError, SunShadowSettings, WindowMode,
    WindowSettings,
};

pub use engine_runtime::{
    AssetId, AssetIdError, AssetMetadata, AssetPathError, AssetRegistry, AssetRoot,
    AssetRootSource, RegistryError, VirtualAssetPath,
};

pub use engine_runtime::{
    AudioClip, AudioPlaybackStats, AudioStats, PlaybackTicket, register_sound_loader,
    register_stream_loader,
};

pub use engine_runtime::{
    ModelGraph, ModelGraphError, ModelInstance, ModelNode, ModelVertex, StaticModel, TextureData,
    TexturedMesh, load_static_gltf, load_static_gltf_from_root,
};

pub use engine_runtime::{FrameDrawLimitError, FrameDrawLimits, FrameDrawStats};

pub use engine_runtime::{
    AffineTransform, AssetView, GameContext, ModelNodeSelector, ModelNodeTransform, ModelPose,
    ModelPoseError, ModelPoseStats,
};

pub use engine_runtime::{
    AlphaMode, MaterialData, SamplerSettings, TextureBinding, TextureFilter, WrapMode,
};

pub use engine_runtime::{
    MaterialAsset, MaterialDocument, ResourceReference, SharedCpuAllocation, TextureAsset,
    TextureColorSpace, TextureSource,
};

pub use engine_runtime::{MaterialBindingStats, MaterialOverrideError, MaterialReference};

pub use engine_runtime::{TextureLevel, TextureMip};

pub use engine_runtime::load_scene_from_asset_root;
pub use engine_runtime::{
    AudioStreamInfo, AudioStreamSettings, AudioStreamSource, AudioStreamState, AudioStreamStats,
    StreamAsset, StreamError,
};
pub use engine_runtime::{StreamLimits, StreamLimitsError};

pub use engine_runtime::{
    AudioBus, AudioDeviceState, AudioDeviceStats, AudioListener, AudioMixError, AudioMixSettings,
    AudioMixStats, AudioOutputInfo, AudioOutputPolicy, AudioOutputSettings,
    AudioOutputSettingsError, DistanceRolloff, DuckingSettings, EmitterRequest, OfflineVoiceMixer,
    SoundId, SoundPolicy, SoundRequest, SpatialError, SpatialSettings, VoiceEnd, VoiceError,
    VoiceHandle, VoiceLimits, VoiceLimitsError, VoiceSettings, VoiceStats,
};

pub use engine_runtime::{AssetSnapshotLimits, AssetSnapshotStats, PinnedAssetRoot};
