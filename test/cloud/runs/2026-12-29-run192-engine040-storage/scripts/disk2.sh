# a real delete on another disk (/dev/shm) than the home, with the delete.rs of maccheck.sh
. ~/.cargo/env; cd ${1:-/dev/shm/r192}/mac; mkdir -p examples
cat > examples/del.rs <<'T'
fn main() { let a: Vec<String> = std::env::args().collect(); println!("{:?}", maccheck::delete::delete_path(std::path::Path::new(&a[1]), (a.len() > 2).then_some(maccheck::delete::DeleteMode::Bin))); }
T
cargo build -q --example del 2>&1 | grep -E "^error" ; E=target/debug/examples/del; export XDG_CURRENT_DESKTOP=x XDG_DATA_HOME=$PWD/data; mkdir -p $XDG_DATA_HOME
B=/dev/shm/.Trash-$(id -u); rm -rf $B /dev/shm/dd; mkdir -p /dev/shm/dd/m; echo 12 > /dev/shm/dd/m/a
echo "folder, bin:"; $E /dev/shm/dd/m bin; find $B -type f; ls -A $XDG_DATA_HOME
echo two > /dev/shm/dd/b; echo "a second one, no mode:"; $E /dev/shm/dd/b; ls $B/files
mkdir /dev/shm/dd/n; echo 1 > /dev/shm/dd/n/x; chmod 500 /dev/shm/dd; echo "its folder cannot be changed:"; $E /dev/shm/dd/n; ls /dev/shm/dd/n; ls -A $XDG_DATA_HOME; chmod 700 /dev/shm/dd
chmod 500 $B; echo "the bin cannot be written, bin and no mode:"; $E /dev/shm/dd/n bin; ls /dev/shm/dd; $E /dev/shm/dd/n; ls /dev/shm/dd; ls -A $XDG_DATA_HOME
chmod 700 $B; rm -rf $B /dev/shm/dd
