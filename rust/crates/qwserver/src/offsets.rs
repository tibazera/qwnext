//! Where the program keeps what the server uses, looked up once: -1 for what it does not have.
use super::*;

macro_rules! offsets {
    ($(#[$doc:meta])* $name:ident, $find:ident: $($key:ident = $text:literal)*) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Default)]
        pub(super) struct $name {
            $(pub $key: i32,)*
        }
        impl $name {
            pub fn new(v: &impl Game) -> Self {
                Self { $($key: v.$find($text),)* }
            }
        }
    };
}
offsets! {
    Fields, field:
    ammo_cells = b"ammo_cells" ammo_nails = b"ammo_nails" ammo_rockets = b"ammo_rockets"
    ammo_shells = b"ammo_shells" armorvalue = b"armorvalue" currentammo = b"currentammo"
    dmg_inflictor = b"dmg_inflictor" dmg_save = b"dmg_save" dmg_take = b"dmg_take" effects = b"effects"
    items = b"items" items2 = b"items2" weapon = b"weapon" weaponframe = b"weaponframe" weaponmodel = b"weaponmodel"
    absmax = b"absmax" absmin = b"absmin" angles = b"angles" avelocity = b"avelocity" blocked = b"blocked"
    button0 = b"button0" button1 = b"button1" button2 = b"button2" chain = b"chain" classname = b"classname"
    colormap = b"colormap" enemy = b"enemy" frags = b"frags" fixangle = b"fixangle" flags = b"flags" frame = b"frame"
    goalentity = b"goalentity" gravity = b"gravity" groundentity = b"groundentity" health = b"health"
    ideal_yaw = b"ideal_yaw" impulse = b"impulse" ltime = b"ltime" maxs = b"maxs" maxspeed = b"maxspeed"
    mins = b"mins" model = b"model" modelindex = b"modelindex" movement = b"movement" movetype = b"movetype"
    netname = b"netname" nextthink = b"nextthink" origin = b"origin" owner = b"owner" size = b"size" skin = b"skin"
    solid = b"solid" takedamage = b"takedamage" teleport_time = b"teleport_time" think = b"think" touch = b"touch"
    v_angle = b"v_angle" velocity = b"velocity" view_ofs = b"view_ofs" waterlevel = b"waterlevel"
    watertype = b"watertype" yaw_speed = b"yaw_speed"
}
offsets! {
    Globals, global:
    this = b"self" other = b"other" time = b"time" frametime = b"frametime" newmis = b"newmis"
    trace_allsolid = b"trace_allsolid" trace_startsolid = b"trace_startsolid" trace_fraction = b"trace_fraction"
    trace_endpos = b"trace_endpos" trace_plane_normal = b"trace_plane_normal" trace_plane_dist = b"trace_plane_dist"
    trace_ent = b"trace_ent" trace_inopen = b"trace_inopen" trace_inwater = b"trace_inwater" msg_entity = b"msg_entity"
    force_retouch = b"force_retouch" serverflags = b"serverflags" parm1 = b"parm1" v_forward = b"v_forward" v_right = b"v_right" v_up = b"v_up"
}
offsets! {
    /// Called by the server; 0 for none.
    Functions, function:
    start_frame = b"StartFrame" pre_think = b"PlayerPreThink" post_think = b"PlayerPostThink"
    new_parms = b"SetNewParms" connect = b"ClientConnect" put_in = b"PutClientInServer"
    disconnect = b"ClientDisconnect" kill = b"ClientKill"
}
