wit_bindgen::generate!({
    world: "quack:review/review",
    path: "../../wit",
    generate_all,
    additional_derives: [PartialEq, Eq],
});
