#version 450

layout(location = 0) in vec3 vNormal;
layout(location = 0) out vec4 outColor;

struct Light {
    vec3 dir;
    vec3 color;
};

#define AMBIENT 0.1

vec3 shade(Light light, vec3 normal) {
    float ndotl = max(dot(normal, light.dir), 0.0);
    if (ndotl > 0.0) {
        return light.color * (AMBIENT + ndotl);
    } else {
        return vec3(AMBIENT);
    }
}

void main() {
    Light sun = Light(normalize(vec3(1.0, 2.0, 3.0)), vec3(1.0));
    outColor = vec4(shade(sun, normalize(vNormal)), 1.0);
}
