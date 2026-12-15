//! Lazy fan-out using independent [`Function::remote`] calls.

use crate::{Error, Function, Result};
#[cfg(feature = "client")]
use futures_util::{stream, Stream, StreamExt};

/// The index in the input iterator and the corresponding result.
pub type MapItem<Out> = (usize, Result<Out>);

/// Which result [`MapStream::next`] should yield first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapOrder {
    /// Preserve input order. Later results can wait behind a slow input.
    Input,
    /// Yield each result when its response is ready.
    Completion,
}

/// A bounded set of remote calls driven by the caller polling [`Self::next`].
/// Dropping the stream stops local polling and further submission. Calls
/// already accepted by Modal may still run.
#[must_use = "poll the stream with next().await to submit inputs"]
pub struct MapStream<S>(S);

#[cfg(feature = "client")]
impl<S: Stream + Unpin> MapStream<S> {
    /// Return the next indexed result, or `None` when the input is exhausted.
    /// An error belongs to that input. Poll again to continue with the rest.
    pub async fn next(&mut self) -> Option<S::Item> {
        self.0.next().await
    }
}

#[cfg(feature = "client")]
impl<S: Stream + Unpin> Stream for MapStream<S> {
    type Item = S::Item;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.get_mut().0.poll_next_unpin(cx)
    }
}

#[cfg(not(feature = "client"))]
impl<S: Iterator> MapStream<S> {
    /// Requires the `client` feature.
    pub async fn next(&mut self) -> Option<S::Item> {
        self.0.next()
    }
}

impl<'a> Function<'a> {
    /// Start a lazy stream of indexed results with at most `max_in_flight`
    /// independent [`remote`](Self::remote) calls. The bound includes responses
    /// waiting to be yielded in input order. No input is read until the first
    /// poll. A zero bound returns [`Error::Config`].
    ///
    /// Each input gets its own submission, retry policy and deadline. Use
    /// [`map`](Self::map) to send a single batch and collect an ordered vector.
    #[cfg(feature = "client")]
    pub fn map_stream<In, Out, I>(
        &self,
        inputs: I,
        max_in_flight: usize,
        order: MapOrder,
    ) -> Result<MapStream<impl Stream<Item = MapItem<Out>> + Unpin + use<'a, In, Out, I>>>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
        I: IntoIterator<Item = In>,
    {
        if max_in_flight == 0 {
            return Err(Error::config("map_stream requires max_in_flight > 0"));
        }
        let app = self.app;
        let name = self.name.clone();
        let calls = stream::iter(inputs.into_iter().enumerate()).map(move |(index, input)| {
            let function = app.function(&name);
            async move { (index, function.remote(input).await) }
        });
        let stream = match order {
            MapOrder::Input => calls.buffered(max_in_flight).left_stream(),
            MapOrder::Completion => calls.buffer_unordered(max_in_flight).right_stream(),
        };
        Ok(MapStream(stream))
    }

    /// Requires the `client` feature.
    #[cfg(not(feature = "client"))]
    pub fn map_stream<In, Out, I>(
        &self,
        _inputs: I,
        _max_in_flight: usize,
        _order: MapOrder,
    ) -> Result<MapStream<std::iter::Empty<MapItem<Out>>>>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".map_stream()"))
    }
}
