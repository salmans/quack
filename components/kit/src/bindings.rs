wit_bindgen::generate!({
    inline: "
        package quack:kit;
        world kit {
            import quack:skill/tools@0.1.0;
            import quack:workspace/types@0.1.0;
            import quack:workspace/history@0.1.0;
        }
    ",
    path: "../../wit",
    generate_all,
    generate_unused_types: true,
    additional_derives: [PartialEq, Eq],
});
