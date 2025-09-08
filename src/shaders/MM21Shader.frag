// Copyright 2025 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
// The source of this file is
// https://source.chromium.org/chromium/chromium/src/+/main:media/gpu/chromeos/shaders/MM21Shader.frag

// Frag shader for MM21->NV12 conversion.

#version 450
#extension GL_EXT_samplerless_texture_functions : require

precision mediump float;
precision mediump int;

layout(location = 0) in mediump vec2 intraTileX;
layout(location = 1) in mediump vec2 intraTileY;

layout(location = 2) in flat highp vec2 yOffset;
layout(location = 3) in flat highp vec2 xOffset;

// Output to the first color attachment (Y plane, Format::R8_UNORM)
layout(location = 0) out float outY;
// Output to the second color attachment (UV plane, Format::R8G8_UNORM)
layout(location = 1) out vec2 outUV;

layout( push_constant ) uniform constants {
layout(offset = 24) vec2 planeStrides;
} pushConstants;

layout(binding = 0) uniform texture2D lumaTexture;
layout(binding = 1) uniform texture2D chromaTexture;

void main() {
    vec2 linearIdx = (floor(intraTileY) * vec2(16.0, 8.0)) + floor(intraTileX) + xOffset;

    // Like in the corresponding vertex shader, we really wanted integer
    // division and modulo, but floating point is faster.
    highp vec2 detiledY = floor(linearIdx / pushConstants.planeStrides);
    highp vec2 detiledX = linearIdx - (detiledY * pushConstants.planeStrides);
    detiledY += yOffset;

    // Fetch Luma (Y)
    outY = texelFetch(lumaTexture, ivec2(detiledX[0], detiledY[0]), 0).r;
    // Fetch Chroma (UV)
    outUV = texelFetch(chromaTexture, ivec2(detiledX[1], detiledY[1]), 0).rg;
}
