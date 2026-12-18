"""Decision callbacks for native batches. Only compact settings and lineage cross here."""

from collections.abc import Callable

from pydantic import BaseModel

from atlas.generation import geography, geology


def operation[T: BaseModel](model: type[T], plan: Callable[[T], BaseModel]) -> Callable[[str], str]:
    def run(payload: str) -> str:
        return plan(model.model_validate_json(payload)).model_dump_json()

    return run


PLANNERS = {
    "geology": operation(geology.Inputs, geology.select),
    "geography": operation(geography.Inputs, geography.select),
    "child": operation(geography.Child, geography.inherit),
}


def dispatch(name: str, payload: str) -> str:
    if name not in PLANNERS:
        raise ValueError("Unknown planning request")
    return PLANNERS[name](payload)
