/* SPDX-License-Identifier: GPL-3.0-or-later */
#include "p460_layout.h"

/* Only initialized scalar data is written. Paths/addresses and padding would
   make the captures machine-dependent. The bridge itself does no pixel math. */
static int p460_snapshot(FILE *file, const p434_t *c, gboolean processed)
{
  const uint8_t *data = c->piece->data;
  if(strcmp(c->m->op, "colorbalancergb") == 0)
  {
    if(processed) return 0;
    const float *lut;
    memcpy(&lut, data + P460_CB_LUT, sizeof lut);
    fwrite(data, 1, 164, file);
    fwrite(data + P460_CB_MAX_CHROMA, 1, 4, file);
    fwrite(data + P460_CB_CHECKER, 1, 36, file);
    fwrite(data + P460_CB_CHECKER_SIZE, 1, 12, file);
    fwrite(lut, sizeof *lut, 512, file);
  }
  else if(!processed)
  {
    fwrite(data + P460_RGB_PARAMS, 1, 516, file);
    fwrite(data + P460_RGB_FLAGS, 1, 16, file);
  }
  else
  {
    fwrite(data + P460_RGB_COEFFS, 1, 52, file);
    dt_draw_curve_t *curves[3];
    memcpy(curves, data + P460_RGB_CURVES, sizeof curves);
    for(int ch = 0; ch < 3; ++ch)
    {
      const CurveData *curve = &curves[ch]->c;
      const uint32_t count = curve->m_numAnchors;
      fwrite(&count, sizeof count, 1, file);
      fwrite(curve->m_anchors, sizeof(CurveAnchorPoint), count, file);
      const uint16_t *samples = curves[ch]->csample.m_Samples;
      const float (*table)[65536] = (const void *)data;
      for(int i = 0; i < 65536; ++i)
        if(table[ch][i] != samples[i] * (1.0f / 65536.0f))
          return fail("rgbcurve table and sample codes disagree");
      fwrite(samples, sizeof *samples, 65536, file);
    }
  }
  if(!processed)
  {
    const dt_iop_order_iccprofile_info_t *p = c->pipe->work_profile_info;
    const int32_t type = p ? (int32_t)p->type : -1;
    fwrite(&type, sizeof type, 1, file);
    if(p)
    {
      fwrite(p->matrix_in, sizeof p->matrix_in, 1, file);
      fwrite(p->matrix_out, sizeof p->matrix_out, 1, file);
      fwrite(&p->nonlinearlut, sizeof p->nonlinearlut, 1, file);
      fwrite(&p->lutsize, sizeof p->lutsize, 1, file);
      fwrite(p->unbounded_coeffs_in, sizeof p->unbounded_coeffs_in, 1, file);
      fwrite(p->unbounded_coeffs_out, sizeof p->unbounded_coeffs_out, 1, file);
      for(int ch = 0; ch < 3; ++ch)
      {
        fwrite(p->lut_in[ch], sizeof(float), p->lut_in[ch][0] < 0 ? 1 : p->lutsize, file);
        fwrite(p->lut_out[ch], sizeof(float), p->lut_out[ch][0] < 0 ? 1 : p->lutsize, file);
      }
    }
  }
  return ferror(file) ? fail("writing p460 piece capture failed") : 0;
}
