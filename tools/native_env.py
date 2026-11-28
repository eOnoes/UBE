"""Explicit diagnostic environment for each native test child; no import side effects."""
import os
from pathlib import Path
DEFAULT_FILTER = ('info,engine_runtime=trace,engine_platform=debug,engine_render=debug,'
                  'engine_mutation_check=debug,engine_street_blockout=debug')

def native_env(extra=None):
    env=os.environ.copy()
    env['UBE_ASSET_ROOT']=str(Path(__file__).resolve().parent.parent/'assets')
    env['RUST_LOG']=env.get('UBE_TEST_RUST_LOG',DEFAULT_FILTER)
    # Native checks parse stable log fields even when started from an interactive console.
    # tracing-subscriber honors a nonempty NO_COLOR by default; do not mutate the owner's environment.
    env['NO_COLOR']='1'
    if extra:env.update(extra)
    return env
