use super::*;

#[test]
fn the_command_worker_is_bounded_by_the_ingress_capacity() {
    let (_ingress_sender, ingress) = async_channel::bounded::<u8>(1);
    let capacity = worker_capacity(&ingress);
    assert_eq!(capacity, 1);
    let (worker_sender, _worker) = async_channel::bounded::<u8>(capacity);
    assert!(worker_sender.try_send(1).is_ok());
    assert!(worker_sender.try_send(2).is_err());
}
