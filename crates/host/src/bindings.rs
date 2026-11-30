wasmtime::component::bindgen!({
    world: "quack:skill/skill",
    path: "../../wit",
    imports: { default: trappable },
    exports: { default: async | store },
    additional_derives: [PartialEq, Eq, serde::Serialize, serde::Deserialize],
});
