use demo_engine::Store;

fn main() {
    let mut store: Store = demo_engine::open();
    println!("{}", store.put("key", "value"));
}
