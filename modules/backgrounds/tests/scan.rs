use super::{images_in, subfolders};

#[test]
fn images_are_found_in_every_subfolder_once_and_sorted() {
    let root = std::env::temp_dir().join(format!("lunox-backgrounds-test-{}", std::process::id()));
    std::fs::create_dir_all(root.join("b/deeper")).unwrap();
    std::fs::create_dir_all(root.join("a")).unwrap();
    for file in ["top.png", "notes.txt", "a/one.jpg", "b/deeper/two.webp"] {
        std::fs::write(root.join(file), b"").unwrap();
    }
    std::os::unix::fs::symlink(&root, root.join("b/loop")).unwrap();
    let images = images_in(&root);
    let folders = subfolders(&root);
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(images, [root.join("a/one.jpg"), root.join("b/deeper/two.webp"), root.join("top.png")]);
    assert_eq!(folders, [root.join("a"), root.join("b")]);
}
