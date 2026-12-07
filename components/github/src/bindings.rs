wit_bindgen::generate!({
    world: "quack:change/github",
    path: "../../wit",
    generate_all,
    additional_derives: [PartialEq, Eq],
});
