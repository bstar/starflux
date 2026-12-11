import os, pathlib, shlex
root=pathlib.Path(__file__).resolve().parents[1]
keys=['LD_LIBRARY_PATH','LIBGL_DRIVERS_PATH','__EGL_VENDOR_LIBRARY_FILENAMES','VK_DRIVER_FILES','ALSA_PLUGIN_DIR','GST_PLUGIN_SYSTEM_PATH_1_0']
# The caller's own values, which programs STAR/FLUX starts get back; see
# src/host_env.rs (PRIVATE), whose list this must match. LIBVA_DRIVERS_PATH is
# set by scripts/run-terminal-client.sh after this file.
recorded=keys+['LIBVA_DRIVERS_PATH']
lines=['export STARFLUX_HOST_'+k+'="${STARFLUX_HOST_'+k+'-${'+k+'-}}"' for k in recorded]
lines+=['export '+k+'='+shlex.quote(os.environ[k]) for k in keys if k in os.environ]
(root/'target/run-env.sh').write_text('\n'.join(lines)+'\n')
