wit_bindgen::generate!({
    world: "quack:batch/batch",
    path: "../../wit",
    generate_all,
    additional_derives: [PartialEq, Eq],
});
