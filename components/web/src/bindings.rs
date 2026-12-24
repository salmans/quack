wit_bindgen::generate!({
    world: "quack:web/web",
    path: "../../wit",
    with: {
        "quack:skill/tools@0.1.0": kit::tools,
    },
    generate_all,
    additional_derives: [PartialEq, Eq],
});
