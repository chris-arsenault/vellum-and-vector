"""Decision callbacks for native batches. Only compact settings and lineage cross here."""

from collections.abc import Callable

from pydantic import BaseModel

from atlas.generation import geography, geology


def operation[T: BaseModel](
    decode: Callable[[str], T], plan: Callable[[T], BaseModel]
) -> Callable[[str], str]:
    def run(payload: str) -> str:
        return plan(decode(payload)).model_dump_json()

    return run


PLANNERS = {
    "geology": operation(geology.Request.decode, geology.Request.plan),
    "geography": operation(geography.Inputs.model_validate_json, geography.select),
    "child": operation(geography.Child.model_validate_json, geography.inherit),
}


def dispatch(name: str, payload: str) -> str:
    if name not in PLANNERS:
        raise ValueError("Unknown planning request")
    return PLANNERS[name](payload)
