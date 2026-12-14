//! DataLoader for `nutrition(product_id)` (M1.4 step 5). The Snapshot is
//! RAM-resident today; the loader interface keeps the boundary so a later
//! DB-backed source can slot in without schema changes.

use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;
use catalog::NutritionProfile;
use data::Snapshot;

/// Loads nutrition by product position in the snapshot.
pub struct NutritionLoader(pub Arc<Snapshot>);

impl Loader<usize> for NutritionLoader {
    type Value = Option<NutritionProfile>;
    type Error = std::convert::Infallible;

    fn load(
        &self,
        keys: &[usize],
    ) -> impl std::future::Future<Output = Result<HashMap<usize, Self::Value>, Self::Error>> + Send
    {
        let snap = self.0.clone();
        let keys = keys.to_vec();
        async move {
            let mut out = HashMap::with_capacity(keys.len());
            for i in keys {
                let v = snap.products.get(i).and_then(|p| p.nutrition);
                out.insert(i, v);
            }
            Ok(out)
        }
    }
}
