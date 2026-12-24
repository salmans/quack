wit_bindgen::generate!({
    world: "quack:syntax/syntax",
    path: "../../wit",
    with: {
        "quack:skill/tools@0.1.0": kit::tools,
        "quack:workspace/types@0.1.0": kit::types,
    },
    generate_all,
    additional_derives: [PartialEq, Eq],
});
