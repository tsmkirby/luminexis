/*
 * this code is auto generated. do not edit. change the sources in tools/introspection/ instead.
 *
 * the parse tree:
 *
 * typedef
 *   struct dt_iop_basecurve_params_t
 *     struct dt_iop_basecurve_node_t
 *       float
 *       x 
 *         default: 0.0
 *         range: 0.0 .. 1.0
 * 
 *       float
 *       y 
 *         default: 0.0
 *         range: 0.0 .. 1.0
 * 
 *     basecurve [3][MAXNODES]
 * 
 *     int
 *     basecurve_nodes [3]
 *       default: 0
 *       range: 0 .. MAXNODES
 * 
 *     int
 *     basecurve_type [3]
 *       default: MONOTONE_HERMITE
 *       range: 0 .. MONOTONE_HERMITE
 * 
 *     int
 *     exposure_fusion 
 *       description: fusion
 *       default: 0
 *       range: G_MININT .. G_MAXINT
 * 
 *     float
 *     exposure_stops 
 *       description: exposure shift
 *       default: 1.0
 *       range: 0.01 .. 4.0
 * 
 *     float
 *     exposure_bias 
 *       description: exposure bias
 *       default: 1.0
 *       range: -1.0 .. 1.0
 * 
 *     enum dt_iop_rgb_norms_t
 *       DT_RGB_NORM_NONE : none
 *       DT_RGB_NORM_LUMINANCE : luminance
 *       DT_RGB_NORM_MAX : max RGB
 *       DT_RGB_NORM_AVERAGE : average RGB
 *       DT_RGB_NORM_SUM : sum RGB
 *       DT_RGB_NORM_NORM : norm RGB
 *       DT_RGB_NORM_POWER : basic power
 *     preserve_colors 
 *       description: preserve colors
 *       default: DT_RGB_NORM_LUMINANCE
 * 
 * dt_iop_basecurve_params_t
 *
 */

#include "C:/Dev/LUMINEXIS/ports/lx-op-basecurve/cref/trace_basecurve.c"

#ifdef __cplusplus
extern "C"
{
#endif

#include <string.h>
#include "common/introspection.h"

static dt_introspection_field_t introspection_linear[14+1]
#if !( defined(__cplusplus) && !defined(__clang__) && defined(__GNUC__) && ((__GNUC__*100 + __GNUC_MINOR__) <= 406) )
= {
{
  .Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"basecurve[0][0].x", (char*)"x", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0][0].x), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve[0][0].x), NULL },
    /*Min*/ 0.0, /*Max*/ 1.0, /*Default*/ 0.0
  }
},
{
  .Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"basecurve[0][0].y", (char*)"y", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0][0].y), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve[0][0].y), NULL },
    /*Min*/ 0.0, /*Max*/ 1.0, /*Default*/ 0.0
  }
},
{
  .Struct = {
    { DT_INTROSPECTION_TYPE_STRUCT, (char*)"dt_iop_basecurve_node_t", (char*)"basecurve[0][0]", (char*)"basecurve[0][0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0][0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve), NULL },
    /*entries*/ 2, /*fields*/ NULL
  }
},
{
  .Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"dt_iop_basecurve_node_t[]", (char*)"basecurve[0]", (char*)"basecurve[0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve[0]), /*type*/ DT_INTROSPECTION_TYPE_STRUCT, /*field*/ &introspection_linear[2]
  }
},
{
  .Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"dt_iop_basecurve_node_t[][]", (char*)"basecurve", (char*)"basecurve", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve), /*type*/ DT_INTROSPECTION_TYPE_ARRAY, /*field*/ &introspection_linear[3]
  }
},
{
  .Int = {
    { DT_INTROSPECTION_TYPE_INT, (char*)"int", (char*)"basecurve_nodes[0]", (char*)"basecurve_nodes[0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_nodes[0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_nodes), NULL },
    /*Min*/ 0, /*Max*/ MAXNODES, /*Default*/ 0
  }
},
{
  .Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"int[]", (char*)"basecurve_nodes", (char*)"basecurve_nodes", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_nodes), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_nodes), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve_nodes), /*type*/ DT_INTROSPECTION_TYPE_INT, /*field*/ &introspection_linear[5]
  }
},
{
  .Int = {
    { DT_INTROSPECTION_TYPE_INT, (char*)"int", (char*)"basecurve_type[0]", (char*)"basecurve_type[0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_type[0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_type), NULL },
    /*Min*/ 0, /*Max*/ MONOTONE_HERMITE, /*Default*/ MONOTONE_HERMITE
  }
},
{
  .Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"int[]", (char*)"basecurve_type", (char*)"basecurve_type", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_type), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_type), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve_type), /*type*/ DT_INTROSPECTION_TYPE_INT, /*field*/ &introspection_linear[7]
  }
},
{
  .Int = {
    { DT_INTROSPECTION_TYPE_INT, (char*)"int", (char*)"exposure_fusion", (char*)"exposure_fusion", N_((char*)"fusion"), sizeof(((dt_iop_basecurve_params_t*)NULL)->exposure_fusion), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, exposure_fusion), NULL },
    /*Min*/ G_MININT, /*Max*/ G_MAXINT, /*Default*/ 0
  }
},
{
  .Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"exposure_stops", (char*)"exposure_stops", N_((char*)"exposure shift"), sizeof(((dt_iop_basecurve_params_t*)NULL)->exposure_stops), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, exposure_stops), NULL },
    /*Min*/ 0.01, /*Max*/ 4.0, /*Default*/ 1.0
  }
},
{
  .Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"exposure_bias", (char*)"exposure_bias", N_((char*)"exposure bias"), sizeof(((dt_iop_basecurve_params_t*)NULL)->exposure_bias), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, exposure_bias), NULL },
    /*Min*/ -1.0, /*Max*/ 1.0, /*Default*/ 1.0
  }
},
{
  .Enum = {
    { DT_INTROSPECTION_TYPE_ENUM, (char*)"dt_iop_rgb_norms_t", (char*)"preserve_colors", (char*)"preserve_colors", N_((char*)"preserve colors"), sizeof(((dt_iop_basecurve_params_t*)NULL)->preserve_colors), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, preserve_colors), NULL },
    /*entries*/ 7, /*values*/ NULL, /*Default*/ DT_RGB_NORM_LUMINANCE
  }
},
{
  .Struct = {
    { DT_INTROSPECTION_TYPE_STRUCT, (char*)"dt_iop_basecurve_params_t", (char*)"", (char*)"", (char*)"", sizeof(dt_iop_basecurve_params_t), 0, NULL },
    /*entries*/ 7, /*fields*/ NULL
  }
},
  { .header = {DT_INTROSPECTION_TYPE_NONE, NULL, NULL, NULL, NULL, 0, 0, NULL} }
}
#endif
;

static dt_introspection_t introspection = {
  8,
  6,
  "dt_iop_basecurve_params_t",
  sizeof(dt_iop_basecurve_params_t),
  &introspection_linear[14-1],
  sizeof(dt_iop_module_t),
  G_STRUCT_OFFSET(dt_iop_module_t, default_params)
};

dt_introspection_field_t* get_introspection_linear()
{
  return introspection_linear;
}

dt_introspection_t* get_introspection()
{
  return &introspection;
}

int introspection_init(struct dt_iop_module_so_t *self, int api_version)
{
  // here we check that the generated code matches the api at compile time and also at runtime
  if(introspection.api_version != DT_INTROSPECTION_VERSION || api_version != DT_INTROSPECTION_VERSION)
    return 1;

#if defined(__cplusplus) && !defined(__clang__) && defined(__GNUC__) && ((__GNUC__*100 + __GNUC_MINOR__) <= 406)
  introspection_linear[0].Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"basecurve[0][0].x", (char*)"x", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0][0].x), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve[0][0].x), NULL },
    /*Min*/ 0.0, /*Max*/ 1.0, /*Default*/ 0.0
  };
  introspection_linear[1].Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"basecurve[0][0].y", (char*)"y", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0][0].y), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve[0][0].y), NULL },
    /*Min*/ 0.0, /*Max*/ 1.0, /*Default*/ 0.0
  };
  introspection_linear[2].Struct = {
    { DT_INTROSPECTION_TYPE_STRUCT, (char*)"dt_iop_basecurve_node_t", (char*)"basecurve[0][0]", (char*)"basecurve[0][0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0][0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve), NULL },
    /*entries*/ 2, /*fields*/ NULL
  };
  introspection_linear[3].Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"dt_iop_basecurve_node_t[]", (char*)"basecurve[0]", (char*)"basecurve[0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve[0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve[0]), /*type*/ DT_INTROSPECTION_TYPE_STRUCT, /*field*/ &introspection_linear[2]
  };
  introspection_linear[4].Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"dt_iop_basecurve_node_t[][]", (char*)"basecurve", (char*)"basecurve", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve), /*type*/ DT_INTROSPECTION_TYPE_ARRAY, /*field*/ &introspection_linear[3]
  };
  introspection_linear[5].Int = {
    { DT_INTROSPECTION_TYPE_INT, (char*)"int", (char*)"basecurve_nodes[0]", (char*)"basecurve_nodes[0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_nodes[0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_nodes), NULL },
    /*Min*/ 0, /*Max*/ MAXNODES, /*Default*/ 0
  };
  introspection_linear[6].Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"int[]", (char*)"basecurve_nodes", (char*)"basecurve_nodes", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_nodes), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_nodes), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve_nodes), /*type*/ DT_INTROSPECTION_TYPE_INT, /*field*/ &introspection_linear[5]
  };
  introspection_linear[7].Int = {
    { DT_INTROSPECTION_TYPE_INT, (char*)"int", (char*)"basecurve_type[0]", (char*)"basecurve_type[0]", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_type[0]), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_type), NULL },
    /*Min*/ 0, /*Max*/ MONOTONE_HERMITE, /*Default*/ MONOTONE_HERMITE
  };
  introspection_linear[8].Array = {
    { DT_INTROSPECTION_TYPE_ARRAY, (char*)"int[]", (char*)"basecurve_type", (char*)"basecurve_type", (char*)"", sizeof(((dt_iop_basecurve_params_t*)NULL)->basecurve_type), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, basecurve_type), NULL },
    /*count*/ G_N_ELEMENTS(((dt_iop_basecurve_params_t*)NULL)->basecurve_type), /*type*/ DT_INTROSPECTION_TYPE_INT, /*field*/ &introspection_linear[7]
  };
  introspection_linear[9].Int = {
    { DT_INTROSPECTION_TYPE_INT, (char*)"int", (char*)"exposure_fusion", (char*)"exposure_fusion", N_((char*)"fusion"), sizeof(((dt_iop_basecurve_params_t*)NULL)->exposure_fusion), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, exposure_fusion), NULL },
    /*Min*/ G_MININT, /*Max*/ G_MAXINT, /*Default*/ 0
  };
  introspection_linear[10].Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"exposure_stops", (char*)"exposure_stops", N_((char*)"exposure shift"), sizeof(((dt_iop_basecurve_params_t*)NULL)->exposure_stops), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, exposure_stops), NULL },
    /*Min*/ 0.01, /*Max*/ 4.0, /*Default*/ 1.0
  };
  introspection_linear[11].Float = {
    { DT_INTROSPECTION_TYPE_FLOAT, (char*)"float", (char*)"exposure_bias", (char*)"exposure_bias", N_((char*)"exposure bias"), sizeof(((dt_iop_basecurve_params_t*)NULL)->exposure_bias), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, exposure_bias), NULL },
    /*Min*/ -1.0, /*Max*/ 1.0, /*Default*/ 1.0
  };
  introspection_linear[12].Enum = {
    { DT_INTROSPECTION_TYPE_ENUM, (char*)"dt_iop_rgb_norms_t", (char*)"preserve_colors", (char*)"preserve_colors", N_((char*)"preserve colors"), sizeof(((dt_iop_basecurve_params_t*)NULL)->preserve_colors), G_STRUCT_OFFSET(dt_iop_basecurve_params_t, preserve_colors), NULL },
    /*entries*/ 7, /*values*/ NULL, /*Default*/ DT_RGB_NORM_LUMINANCE
  };
  introspection_linear[13].Struct = {
    { DT_INTROSPECTION_TYPE_STRUCT, (char*)"dt_iop_basecurve_params_t", (char*)"", (char*)"", (char*)"", sizeof(dt_iop_basecurve_params_t), 0, NULL },
    /*entries*/ 7, /*fields*/ NULL
  };
  introspection_linear[14].header = {DT_INTROSPECTION_TYPE_NONE, NULL, NULL, NULL, NULL, 0, 0, NULL};
#endif

  for(int i = 0; i <= 14; i++)
    introspection_linear[i].header.so = self;

  static dt_introspection_field_t *f2[] = {
    &introspection_linear[0],
    &introspection_linear[1],
    NULL
  };
  static dt_introspection_type_enum_tuple_t f12[] = { 
    { "DT_RGB_NORM_NONE", DT_RGB_NORM_NONE, N_((char*)"none") },
    { "DT_RGB_NORM_LUMINANCE", DT_RGB_NORM_LUMINANCE, N_((char*)"luminance") },
    { "DT_RGB_NORM_MAX", DT_RGB_NORM_MAX, N_((char*)"max RGB") },
    { "DT_RGB_NORM_AVERAGE", DT_RGB_NORM_AVERAGE, N_((char*)"average RGB") },
    { "DT_RGB_NORM_SUM", DT_RGB_NORM_SUM, N_((char*)"sum RGB") },
    { "DT_RGB_NORM_NORM", DT_RGB_NORM_NORM, N_((char*)"norm RGB") },
    { "DT_RGB_NORM_POWER", DT_RGB_NORM_POWER, N_((char*)"basic power") },
    { NULL, 0 },
  };
  static dt_introspection_field_t *f13[] = {
    &introspection_linear[4],
    &introspection_linear[6],
    &introspection_linear[8],
    &introspection_linear[9],
    &introspection_linear[10],
    &introspection_linear[11],
    &introspection_linear[12],
    NULL
  };

  introspection_linear[2].Struct.fields = f2;
  introspection_linear[12].Enum.values = f12;
  introspection_linear[13].Struct.fields = f13;

  return 0;
}

void * get_p(const void * param, const char * name)
{
  dt_iop_basecurve_params_t * p = (dt_iop_basecurve_params_t*)param;
  if(!strcmp(name, "basecurve[0][0].x"))
    return &(p->basecurve[0][0].x);
  else if(!strcmp(name, "basecurve[0][0].y"))
    return &(p->basecurve[0][0].y);
  else if(!strcmp(name, "basecurve[0][0]"))
    return &(p->basecurve[0][0]);
  else if(!strcmp(name, "basecurve[0]"))
    return &(p->basecurve[0]);
  else if(!strcmp(name, "basecurve"))
    return &(p->basecurve);
  else if(!strcmp(name, "basecurve_nodes[0]"))
    return &(p->basecurve_nodes[0]);
  else if(!strcmp(name, "basecurve_nodes"))
    return &(p->basecurve_nodes);
  else if(!strcmp(name, "basecurve_type[0]"))
    return &(p->basecurve_type[0]);
  else if(!strcmp(name, "basecurve_type"))
    return &(p->basecurve_type);
  else if(!strcmp(name, "exposure_fusion"))
    return &(p->exposure_fusion);
  else if(!strcmp(name, "exposure_stops"))
    return &(p->exposure_stops);
  else if(!strcmp(name, "exposure_bias"))
    return &(p->exposure_bias);
  else if(!strcmp(name, "preserve_colors"))
    return &(p->preserve_colors);
  else
    return NULL;
}

dt_introspection_field_t * get_f(const char * name)
{
  if(!g_ascii_strcasecmp(name, "basecurve[0][0].x"))
    return &(introspection_linear[0]);
  else if(!g_ascii_strcasecmp(name, "basecurve[0][0].y"))
    return &(introspection_linear[1]);
  else if(!g_ascii_strcasecmp(name, "basecurve[0][0]"))
    return &(introspection_linear[2]);
  else if(!g_ascii_strcasecmp(name, "basecurve[0]"))
    return &(introspection_linear[3]);
  else if(!g_ascii_strcasecmp(name, "basecurve"))
    return &(introspection_linear[4]);
  else if(!g_ascii_strcasecmp(name, "basecurve_nodes[0]"))
    return &(introspection_linear[5]);
  else if(!g_ascii_strcasecmp(name, "basecurve_nodes"))
    return &(introspection_linear[6]);
  else if(!g_ascii_strcasecmp(name, "basecurve_type[0]"))
    return &(introspection_linear[7]);
  else if(!g_ascii_strcasecmp(name, "basecurve_type"))
    return &(introspection_linear[8]);
  else if(!g_ascii_strcasecmp(name, "exposure_fusion"))
    return &(introspection_linear[9]);
  else if(!g_ascii_strcasecmp(name, "exposure_stops"))
    return &(introspection_linear[10]);
  else if(!g_ascii_strcasecmp(name, "exposure_bias"))
    return &(introspection_linear[11]);
  else if(!g_ascii_strcasecmp(name, "preserve_colors"))
    return &(introspection_linear[12]);
  else
    return NULL;
}

#ifdef __cplusplus
}
#endif

