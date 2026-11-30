wit_bindgen::generate!({
    world: "quack:feedback/feedback",
    path: "../../wit",
    generate_all,
    additional_derives: [PartialEq, Eq],
});
