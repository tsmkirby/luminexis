use super::{GpuPipe, IMAGE, Stage, bind_n};
use crate::{
    raw_input::RawSource,
    raw_prefix::{
        StockCache,
        retouch::{Store, upstream},
    },
};
use lx_gc_retouch::{Rect, Retouch};
use lx_history::History;
use lx_op_finalscale::Roi;

#[derive(Default)]
pub(super) struct Repairs {
    store: Store,
    reader: StockCache,
    key: Option<(u64, Rect, u32, Retouch)>,
    upload: Option<wgpu::Buffer>,
    count: u32,
    // (tile revision, first pixel, reserved end). A move normally fits its
    // old slot even when subpixel placement adds or removes a few pixels.
    slots: Vec<(u64, u32, u32)>,
    scratch: Vec<f32>,
    // The scale shown before this one. A zoomed drag keeps refreshing Fit.
    other: Option<Box<Repairs>>,
}

impl GpuPipe {
    pub(crate) fn prepare_repairs(
        &mut self,
        source: &RawSource,
        h: &History,
        full: [u32; 2],
        r: Roi,
    ) -> Result<(), String> {
        if h.retouch.is_empty() && self.repairs.is_none() {
            return Ok(());
        }
        let mut state = self.repairs.take().unwrap_or_default();
        if !h.retouch.is_empty() {
            if r.x < 0 || r.y < 0 {
                return Err("negative repair origin".into());
            }
            let view = Rect {
                x: r.x as usize,
                y: r.y as usize,
                w: r.width as usize,
                h: r.height as usize,
            };
            let key = (
                upstream(source, h)?,
                view,
                r.scale.to_bits(),
                h.retouch.clone(),
            );
            let swapped = state.key.as_ref().is_some_and(|k| k.2 != key.2);
            if swapped {
                let mut next = state.other.take().unwrap_or_default();
                std::mem::swap(&mut next.reader, &mut state.reader);
                next.other = Some(state);
                state = next;
            }
            let same = state.key.as_ref() == Some(&key);
            if same && !swapped {
                self.repairs = Some(state);
                return Ok(());
            }
            if !same {
                self.upload_repairs(&mut state, source, h, full, r, view)?;
                state.key = Some(key);
            }
            self.repairs = Some(state);
        }
        self.release_ambient();
        if let Some(c) = self.grouped_camera.as_mut() {
            c.last_haze = None;
        }
        self.plan.touch(Stage::Lens);
        Ok(())
    }

    fn upload_repairs(
        &mut self,
        state: &mut Repairs,
        source: &RawSource,
        h: &History,
        full: [u32; 2],
        r: Roi,
        view: Rect,
    ) -> Result<(), String> {
        state
            .store
            .prepare(source, h, full, r.scale, view, None, &mut state.reader)?;
        let mut spans = Vec::new();
        let mut tiles = Vec::<(u64, u32)>::new();
        state.store.versioned_runs(view, |revision, i, p| {
            if tiles.last().is_none_or(|t| t.0 != revision) {
                tiles.push((revision, 0));
            }
            let index = tiles.len() - 1;
            let len = (p.len() / 4) as u32;
            spans.push([i as u32 / 4, len, tiles[index].1, index as u32]);
            tiles[index].1 += len;
        });
        let limit = self.core.device.limits().max_storage_buffer_binding_size as u64;
        let layout = |padded: bool| {
            let mut end = spans.len() as u32 + 1;
            if padded {
                end = end.next_multiple_of(256);
            }
            let slots = tiles
                .iter()
                .map(|&(revision, n)| {
                    let start = end;
                    end += if padded { n.next_multiple_of(256) } else { n };
                    (revision, start, end)
                })
                .collect::<Vec<_>>();
            (slots, 16 * u64::from(end))
        };
        let (mut slots, mut bytes) = layout(true);
        if bytes > limit {
            (slots, bytes) = layout(false);
        }
        for span in &mut spans {
            span[2] += slots[span[3] as usize].1;
        }
        spans.sort_by_key(|s| s[0] / view.w as u32);
        state.count = spans.len() as u32;
        if state.count > 0 {
            let mut end = state.count;
            for i in (0..spans.len()).rev() {
                if i + 1 < spans.len()
                    && spans[i][0] / view.w as u32 != spans[i + 1][0] / view.w as u32
                {
                    end = i as u32 + 1;
                }
                spans[i][3] = end;
            }
            if bytes > self.core.device.limits().max_storage_buffer_binding_size as u64 {
                return Err("repair upload exceeds device limit".into());
            }
            if state.upload.as_ref().is_none_or(|b| b.size() < bytes) {
                if let Some(old) = state.upload.take() {
                    let n = old.size();
                    self.pool.recycle(old, n, IMAGE);
                }
                state.upload = Some(self.pooled("repair spans", bytes));
                state.slots.clear();
            }
            let buf = state.upload.as_ref().unwrap();
            self.core
                .queue
                .write_buffer(buf, 0, bytemuck::cast_slice(&[state.count, 0, 0, 0]));
            self.core
                .queue
                .write_buffer(buf, 16, bytemuck::cast_slice(&spans));
            let same_view = state.key.as_ref().is_some_and(|k| k.1 == view);
            let mut index = 0;
            let mut written = 0;
            let scratch = &mut state.scratch;
            scratch.clear();
            state.store.versioned_runs(view, |_, _, pixels| {
                let slot = slots[index];
                let dirty = !same_view || state.slots.get(index) != Some(&slot);
                if dirty {
                    scratch.extend_from_slice(pixels);
                }
                written += (pixels.len() / 4) as u32;
                if written == tiles[index].1 {
                    if dirty {
                        self.core.queue.write_buffer(
                            buf,
                            16 * u64::from(slot.1),
                            bytemuck::cast_slice(scratch.as_slice()),
                        );
                        scratch.clear();
                    }
                    index += 1;
                    written = 0;
                }
            });
        }
        state.store.finish_runs();
        state.slots = slots;
        Ok(())
    }

    pub(super) fn overlay_repairs(&self, camera: &wgpu::Buffer, extent: [u32; 2]) {
        let Some(state) = &self.repairs else { return };
        if state.count == 0 {
            return;
        }
        let r = state.key.as_ref().unwrap().1;
        debug_assert_eq!(extent, [r.w as u32, r.h as u32]);
        let group = bind_n(
            &self.core.device,
            &self.repair_pipe.layout,
            &[camera, state.upload.as_ref().unwrap()],
        );
        let mut encoder = self.core.device.create_command_encoder(&Default::default());
        self.record(
            &mut encoder,
            &self.repair_pipe.pipeline,
            &group,
            state.count.min(65535),
            state.count.div_ceil(65535),
            None,
            None,
        );
        self.core.queue.submit([encoder.finish()]);
    }
}
