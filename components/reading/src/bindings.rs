wit_bindgen::generate!({
    world: "quack:reading/reading",
    path: "../../wit",
    with: {
        "quack:skill/tools@0.1.0": kit::tools,
        "quack:workspace/types@0.1.0": kit::types,
        "quack:workspace/history@0.1.0": kit::history,
    },
    generate_all,
    additional_derives: [PartialEq, Eq],
});
