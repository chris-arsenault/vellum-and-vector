FROM python:3.12-slim
ENV PYTHONPATH=/opt/atlas/app ATLAS_GENERATION_BIN=/opt/atlas/app/atlas_generation
COPY dist/python/ /opt/atlas/app/
COPY frontend/dist/ /opt/atlas/frontend/
RUN chmod -R a+rX /opt/atlas && mkdir -p /data /scratch && chown 1000:1000 /data /scratch
USER 1000:1000
CMD ["python", "-m", "atlas.hosts.lan"]
