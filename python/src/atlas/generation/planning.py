"""Decision callbacks for native batches. Only compact settings and lineage cross here."""

from atlas.generation import geography, geology


def dispatch(name: str, payload: str) -> str:
    match name:
        case "geology":
            return geology.select(geology.Inputs.model_validate_json(payload)).model_dump_json()
        case "geography":
            return geography.select(geography.Inputs.model_validate_json(payload)).model_dump_json()
        case "child":
            return geography.inherit(geography.Child.model_validate_json(payload)).model_dump_json()
        case "controls":
            return geography.Edit.model_validate_json(payload).canonical().model_dump_json()
        case _:
            raise ValueError("Unknown planning request")
