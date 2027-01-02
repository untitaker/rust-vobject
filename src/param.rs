use std::collections::BTreeMap;

/// Property parameter names mapped to their individual values.
pub type Parameters = BTreeMap<String, Vec<String>>;

#[macro_export]
macro_rules! parameters(
    { $($key:expr => $values:expr),* $(,)? } => {{
        #[allow(unused_mut)]
        {
            let mut m = $crate::param::Parameters::new();
            $( m.insert(
                $key.into(),
                ::std::iter::IntoIterator::into_iter($values)
                    .map(::std::convert::Into::into)
                    .collect(),
            ); )*
            m
        }
    }};
);
