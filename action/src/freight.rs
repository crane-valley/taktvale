use taktvale_expedition::frontier::{
    Supplies,
    campaign::{Book, Outpost, Progress},
};
use taktvale_settlement::{
    Id,
    host::{Delivery, Depot, Shipment, Store, Village},
};

type Result<T> = std::result::Result<T, &'static str>;

fn materials(load: Supplies) -> [u8; 3] {
    [load.timber, load.stone, load.berries]
}

pub fn provision(home: &Store, tip: &str, storehouse: Id, book: Book) -> Result<Book> {
    home.can_send(tip, storehouse, materials(book.definition().depot))?;
    book.provision(Outpost {
        tip: tip.to_owned(),
        storehouse,
    })
}

pub fn delivery(home: &Store, book: &Book, progress: &[u8]) -> Result<Delivery> {
    let from = book
        .definition()
        .outpost
        .as_ref()
        .ok_or("unprovisioned_campaign")?;
    home.confirm(&from.tip)?;
    let progress = Progress::read(book, progress)?;
    let (depot, journey) = progress.cargo()?;
    let mut returned = [0; 3];
    for (slot, count) in returned.iter_mut().zip(depot) {
        *slot = u8::try_from(count).map_err(|_| "storehouse_full")?;
    }
    home.delivery(
        &from.tip,
        Shipment {
            storehouse: from.storehouse,
            sent: materials(book.definition().depot),
            returned,
            journey,
        },
    )
}
