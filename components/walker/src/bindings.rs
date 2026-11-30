wit_bindgen::generate!({
    world: "quack:walk/walk",
    path: "../../wit",
    generate_all,
    additional_derives: [PartialEq, Eq],
});
